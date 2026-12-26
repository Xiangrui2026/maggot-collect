use super::*;
use crate::{
    answers::{self, Answers},
    spec::{Kind, Plan},
    storage::Key,
};
use axum::extract::{
    Multipart, Path,
    multipart::{Field, MultipartError},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const MIB: u64 = 1024 * 1024;
pub const FILE_LIMIT: u64 = 100 * MIB;
pub const TOTAL: u64 = 500 * MIB;
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Attachment {
    pub field: String,
    pub name: String,
    pub key: Key,
    pub size: u64,
    pub sha256: String,
}
pub async fn reserve(s: &App) -> Result<Key> {
    let key = Key::new();
    sqlx::query("INSERT INTO garbage VALUES($1,$2)")
        .bind(key.as_str())
        .bind(now() + 10800)
        .execute(&s.db)
        .await?;
    Ok(key)
}
pub async fn clean(s: &App) -> Result<()> {
    sqlx::query("DELETE FROM tickets WHERE expires<=$1")
        .bind(now())
        .execute(&s.db)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE expires<=$1")
        .bind(now())
        .execute(&s.db)
        .await?;
    let batch =
        sqlx::query_scalar::<_, String>("SELECT object_key FROM garbage WHERE after<=$1 LIMIT 128")
            .bind(now())
            .fetch_all(&s.db)
            .await?;
    for raw in batch {
        if let Ok(key) = Key::try_from(raw)
            && s.objects.delete(&key).await.is_ok()
        {
            sqlx::query("DELETE FROM garbage WHERE object_key=$1")
                .bind(key.as_str())
                .execute(&s.db)
                .await?;
        }
    }
    Ok(())
}
fn invalid(e: MultipartError) -> Error {
    if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
        Error::too_large()
    } else {
        Error::bad("上传中断或请求格式错误")
    }
}
async fn save(
    s: &App,
    mut part: Field<'_>,
    field: &str,
    total: &mut u64,
    staged: &mut Vec<Key>,
) -> Result<Attachment> {
    let name = part
        .file_name()
        .unwrap_or("")
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    check(
        !name.is_empty() && name.len() <= 512 && !name.chars().any(char::is_control),
        "文件名无效或过长",
    )?;
    s.objects.check(FILE_LIMIT).await?;
    let key = reserve(s).await?;
    staged.push(key.clone());
    let mut upload = s.objects.begin(&key).await?;
    let mut hash = Sha256::new();
    let mut size = 0;
    let write: Result<()> = async {
        while let Some(chunk) = part.chunk().await.map_err(invalid)? {
            size += chunk.len() as u64;
            *total += chunk.len() as u64;
            if size > FILE_LIMIT || *total > TOTAL {
                return Err(Error::too_large());
            }
            hash.update(&chunk);
            upload.write(chunk).await?;
        }
        check(size != 0, "不能上传空文件")
    }
    .await;
    if let Err(e) = write {
        let _ = upload.abort().await;
        return Err(e);
    }
    upload.finish().await?;
    Ok(Attachment {
        field: field.to_owned(),
        name,
        key,
        size,
        sha256: format!("{:x}", hash.finalize()),
    })
}
async fn receive(
    s: &App,
    plan: &Plan,
    mut parts: Multipart,
    staged: &mut Vec<Key>,
) -> Result<(Answers, Vec<Attachment>, u64)> {
    let mut input = None;
    let mut total = 0;
    let mut files = Vec::new();
    while let Some(mut part) = parts.next_field().await.map_err(invalid)? {
        let name = part.name().unwrap_or("").to_owned();
        if name == "answers" {
            check(input.is_none(), "答卷重复")?;
            let mut raw = vec![];
            while let Some(chunk) = part.chunk().await.map_err(invalid)? {
                check(raw.len() + chunk.len() <= 256 * 1024, "请缩短填写内容")?;
                raw.extend_from_slice(&chunk)
            }
            input = Some(answers::parse(
                plan,
                serde_json::from_slice(&raw).map_err(|_| Error::bad("答卷格式错误"))?,
            )?);
        } else {
            let field = name.strip_prefix("file:").unwrap_or("");
            check(
                plan.field(field).is_some_and(|f| f.kind == Kind::File),
                "未定义的文件字段",
            )?;
            check(files.len() < 10, "每次提交最多上传 10 个文件")?;
            files.push(save(s, part, field, &mut total, staged).await?);
        }
    }
    let mut a = input.ok_or_else(|| Error::bad("缺少答卷"))?;
    for f in plan.fields().filter(|f| f.kind == Kind::File) {
        let names = files
            .iter()
            .filter(|x| x.field == f.name)
            .map(|x| x.name.clone())
            .collect::<Vec<_>>();
        check(
            !f.required || !names.is_empty(),
            format!("请上传「{}」", f.name),
        )?;
        a.entry(f.name.clone()).or_default().text = names.join("、");
    }
    Ok((a, files, total))
}
fn expired() -> Error {
    Error::new(
        StatusCode::UNAUTHORIZED,
        "填写凭证已失效或收集已暂停，请重新验证",
    )
}
pub async fn submit(
    State(s): State<App>,
    Path(form): Path<String>,
    h: HeaderMap,
    parts: Multipart,
) -> Reply {
    let _permit = s.limits.uploads.try_acquire().map_err(|_| Error::busy())?;
    let token = h
        .get("x-ticket")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(expired)?;
    let digest = auth::digest(token);
    let src=sqlx::query_scalar::<_,String>("SELECT plan FROM forms f JOIN tickets t ON t.form=f.id WHERE t.digest=$1 AND t.form=$2 AND f.active AND t.expires>$3")
        .bind(&digest).bind(&form).bind(now()).fetch_optional(&s.db).await?.ok_or_else(expired)?;
    let plan = Plan::from_db(&src)?;
    let mut staged = vec![];
    let result=async{
        let (a,files,total)=tokio::time::timeout(Duration::from_secs(3600),receive(&s,&plan,parts,&mut staged)).await.map_err(|_|Error::bad("上传超时，请重试"))??;
        let raw=json!(a).to_string();
        let mut tx=pg::write(&s.db).await?;
        let valid=sqlx::query("DELETE FROM tickets WHERE digest=$1 AND form=$2 AND expires>$3 AND EXISTS(SELECT 1 FROM forms WHERE id=$4 AND active)")
            .bind(&digest).bind(&form).bind(now()).bind(&form).execute(&mut *tx).await?;
        if valid.rows_affected()!=1{return Err(expired())}
        let (count,chars):(i64,i64)=sqlx::query_as("SELECT count(*),coalesce(sum(octet_length(answers)),0) FROM responses WHERE form=$1").bind(&form).fetch_one(&mut *tx).await?;
        check(count<3000&&chars+raw.len() as i64<=16*1024*1024,"本收集器答卷容量已满，请联系发布者")?;
        let used:i64=sqlx::query_scalar("SELECT coalesce(sum(bytes)::bigint,0) FROM responses").fetch_one(&mut *tx).await?;
        check(used+total as i64<=s.max_bytes,"附件存储配额不足，请联系管理员")?;
        sqlx::query("INSERT INTO responses(id,form,seq,submitted,answers,files,bytes) VALUES($1,$2,$3,$4,$5,$6,$7)")
            .bind(id()).bind(&form).bind(count+1).bind(now()).bind(raw).bind(json!(files).to_string()).bind(total as i64).execute(&mut *tx).await?;
        for key in &staged{
            sqlx::query("DELETE FROM garbage WHERE object_key=$1").bind(key.as_str()).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        s.wake.notify_one();
        Ok(Json(json!({"ok":true,"number":count+1})))
    }.await;
    if result.is_err() {
        for key in staged {
            let _ = sqlx::query("UPDATE garbage SET after=$1 WHERE object_key=$2")
                .bind(now())
                .bind(key.as_str())
                .execute(&s.db)
                .await;
        }
    }
    result
}
