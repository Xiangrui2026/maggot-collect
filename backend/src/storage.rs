//! Durable attachment storage. No filesystem paths, URLs or bucket credentials
//! are exposed to the form and export layers.
use async_trait::async_trait;
use axum::body::Bytes;
use serde::{Deserialize, Serialize};
use std::{
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::{
    fs,
    io::{AsyncRead, AsyncWriteExt, BufWriter},
};

pub type Store = Arc<dyn ObjectStore>;
pub type Reader = Box<dyn AsyncRead + Unpin + Send>;
#[derive(Clone, Debug, Hash, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Key(String);
impl Key {
    pub fn new() -> Self {
        Self(crate::id())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl TryFrom<String> for Key {
    type Error = &'static str;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        if s.len() == 32
            && s.bytes()
                .all(|x| x.is_ascii_digit() || matches!(x, b'a'..=b'f'))
        {
            Ok(Self(s))
        } else {
            Err("invalid object key")
        }
    }
}
#[async_trait]
pub trait ObjectStore: Send + Sync {
    /// Stage a unique object. Readers must not see bytes before finish.
    async fn begin(&self, key: &Key) -> io::Result<Box<dyn Upload>>;
    async fn open(&self, key: &Key) -> io::Result<Reader>;
    /// Idempotent. Remove both committed data and abandoned staged writes.
    async fn delete(&self, key: &Key) -> io::Result<()>;
    /// Verify availability and enough headroom for the next operation.
    async fn check(&self, required: u64) -> io::Result<()>;
}
#[async_trait]
pub trait Upload: Send {
    async fn write(&mut self, part: Bytes) -> io::Result<()>;
    async fn finish(self: Box<Self>) -> io::Result<()>;
    async fn abort(self: Box<Self>) -> io::Result<()>;
}
pub struct Local {
    root: PathBuf,
    reserve: u64,
}
impl Local {
    pub async fn connect(dir: &Path, reserve: u64) -> io::Result<Store> {
        fs::create_dir_all(dir).await?;
        let local = Self {
            root: dir.to_owned(),
            reserve,
        };
        local.check(0).await?;
        Ok(Arc::new(local))
    }
    fn path(&self, key: &Key) -> PathBuf {
        self.root.join(&key.as_str()[..2]).join(key.as_str())
    }
}
async fn remove(path: PathBuf) -> io::Result<()> {
    match fs::remove_file(path).await {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
struct DiskUpload {
    file: BufWriter<fs::File>,
    path: PathBuf,
}
#[async_trait]
impl Upload for DiskUpload {
    async fn write(&mut self, part: Bytes) -> io::Result<()> {
        self.file.write_all(&part).await
    }
    async fn finish(mut self: Box<Self>) -> io::Result<()> {
        self.file.flush().await?;
        self.file.get_ref().sync_all().await?;
        drop(self.file);
        fs::rename(self.path.with_extension("part"), self.path).await
    }
    async fn abort(self: Box<Self>) -> io::Result<()> {
        drop(self.file);
        remove(self.path.with_extension("part")).await
    }
}
#[async_trait]
impl ObjectStore for Local {
    async fn begin(&self, key: &Key) -> io::Result<Box<dyn Upload>> {
        let path = self.path(key);
        fs::create_dir_all(path.parent().unwrap()).await?;
        let file = fs::File::create_new(path.with_extension("part")).await?;
        Ok(Box::new(DiskUpload {
            file: BufWriter::with_capacity(128 * 1024, file),
            path,
        }))
    }
    async fn open(&self, key: &Key) -> io::Result<Reader> {
        Ok(Box::new(fs::File::open(self.path(key)).await?))
    }
    async fn delete(&self, key: &Key) -> io::Result<()> {
        let path = self.path(key);
        remove(path.with_extension("part")).await?;
        remove(path).await
    }
    async fn check(&self, required: u64) -> io::Result<()> {
        let dir = self.root.clone();
        let threshold = self.reserve.saturating_add(required);
        tokio::task::spawn_blocking(move || {
            if fs2::available_space(&dir)? < threshold {
                return Err(io::Error::from(ErrorKind::StorageFull));
            }
            tempfile::tempfile_in(dir).map(drop)
        })
        .await?
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::{collections::HashMap, sync::Mutex};
    use tokio::io::AsyncReadExt;
    type Objects = Arc<Mutex<HashMap<Key, Vec<u8>>>>;
    #[derive(Default)]
    pub struct Memory(Objects);
    struct Buffer(Objects, Key, Vec<u8>);
    #[async_trait]
    impl Upload for Buffer {
        async fn write(&mut self, part: Bytes) -> io::Result<()> {
            self.2.extend_from_slice(&part);
            Ok(())
        }
        async fn finish(self: Box<Self>) -> io::Result<()> {
            self.0.lock().unwrap().insert(self.1, self.2);
            Ok(())
        }
        async fn abort(self: Box<Self>) -> io::Result<()> {
            Ok(())
        }
    }
    #[async_trait]
    impl ObjectStore for Memory {
        async fn begin(&self, key: &Key) -> io::Result<Box<dyn Upload>> {
            Ok(Box::new(Buffer(self.0.clone(), key.clone(), vec![])))
        }
        async fn open(&self, key: &Key) -> io::Result<Reader> {
            let data = self
                .0
                .lock()
                .unwrap()
                .get(key)
                .cloned()
                .ok_or(ErrorKind::NotFound)?;
            Ok(Box::new(io::Cursor::new(data)))
        }
        async fn delete(&self, key: &Key) -> io::Result<()> {
            self.0.lock().unwrap().remove(key);
            Ok(())
        }
        async fn check(&self, _: u64) -> io::Result<()> {
            Ok(())
        }
    }
    async fn contract(store: Store) {
        let key = Key::new();
        let mut upload = store.begin(&key).await.unwrap();
        upload.write("a".into()).await.unwrap();
        assert!(store.open(&key).await.is_err());
        upload.abort().await.unwrap();
        let mut upload = store.begin(&key).await.unwrap();
        for part in ["hello", " world"] {
            upload.write(part.into()).await.unwrap()
        }
        upload.finish().await.unwrap();
        let mut actual = vec![];
        store
            .open(&key)
            .await
            .unwrap()
            .read_to_end(&mut actual)
            .await
            .unwrap();
        assert_eq!(actual, b"hello world");
        store.delete(&key).await.unwrap();
        store.delete(&key).await.unwrap();
        assert!(store.open(&key).await.is_err());
        assert!(Key::try_from("../unsafe".to_owned()).is_err());
    }
    #[tokio::test]
    async fn both_stores_obey_the_same_contract() {
        let dir = tempfile::tempdir().unwrap();
        contract(Local::connect(dir.path(), 0).await.unwrap()).await;
        contract(Arc::new(Memory::default())).await;
    }
}
