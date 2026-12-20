//! The credential never leaves this module. Saved metadata is authenticated with it.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use multi_llm_lib::{Input, Model, Options};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use serde::Deserialize;

pub struct Vault(LessSafeKey);
fn locked() -> Error {
    Error::unavailable("无法打开模型配置，请检查主密钥")
}
impl Vault {
    pub fn new(bytes: &[u8]) -> anyhow::Result<Self> {
        Ok(Self(LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, bytes).map_err(|_| {
                anyhow::anyhow!("COLLECT_MASTER must be 32 random bytes encoded as base64")
            })?,
        )))
    }
    pub fn load(dev: bool) -> anyhow::Result<Self> {
        let bytes = match env::var("COLLECT_MASTER") {
            Ok(s) => STANDARD.decode(s)?,
            Err(_) if dev => vec![0; 32],
            _ => anyhow::bail!("missing COLLECT_MASTER"),
        };
        Self::new(&bytes)
    }
    fn seal(&self, aad: &str, secret: &str) -> Result<Vec<u8>> {
        let nonce = rand::random::<[u8; 12]>();
        let mut bytes = secret.as_bytes().to_vec();
        self.0
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad),
                &mut bytes,
            )
            .map_err(|_| locked())?;
        Ok([nonce.as_slice(), &bytes].concat())
    }
    fn open(&self, aad: &str, mut bytes: Vec<u8>) -> Result<String> {
        let (nonce, cipher) = bytes.split_at_mut_checked(12).ok_or_else(locked)?;
        let plain = self
            .0
            .open_in_place(
                Nonce::try_assume_unique_for_key(nonce).map_err(|_| locked())?,
                Aad::from(aad),
                cipher,
            )
            .map_err(|_| locked())?;
        String::from_utf8(plain.to_vec()).map_err(|_| locked())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    provider: String,
    model: String,
    endpoint: String,
    key: String,
}
impl Config {
    fn context(&self) -> String {
        json!([self.provider, self.model, self.endpoint]).to_string()
    }
    fn client(&self) -> Result<Model> {
        check(
            matches!(
                self.provider.as_str(),
                "deepseek" | "openai" | "anthropic" | "custom"
            ),
            "请选择服务商",
        )?;
        check(self.model.len() <= 160, "模型名称过长")?;
        check(
            (1..=4096).contains(&self.key.len()) && self.key.bytes().all(|c| c.is_ascii_graphic()),
            "请填写有效的 API Key",
        )?;
        Model::new(
            &self.provider,
            self.model.trim(),
            &self.key,
            self.endpoint.trim(),
        )
        .map_err(|_| {
            Error::bad("模型名称或服务地址无效。自定义服务须使用公网 HTTPS 域名和标准端口")
        })
    }
}
pub async fn current(State(s): State<App>, u: User) -> Reply {
    u.require_superuser()?;
    let row: Option<(String, String, String)> =
        sqlx::query_as("SELECT provider,model,endpoint FROM ai_config")
            .fetch_optional(&s.db)
            .await?;
    Ok(Json(
        json!({"config":row.map(|(provider,model,endpoint)|json!({"provider":provider,"model":model,"endpoint":endpoint}))}),
    ))
}
pub async fn save(State(s): State<App>, u: User, Json(c): Json<Config>) -> Reply {
    u.require_superuser()?;
    c.client()?;
    let sealed = s.vault.seal(&c.context(), &c.key)?;
    let mut tx = s.db.begin().await?;
    sqlx::query("INSERT OR REPLACE INTO ai_config VALUES(1,?,?,?,?,?)")
        .bind(&c.provider)
        .bind(&c.model)
        .bind(&c.endpoint)
        .bind(sealed)
        .bind(id())
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO ai_audit VALUES(?,?,'save')")
        .bind(now())
        .bind(&u.sub)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
pub async fn remove(State(s): State<App>, u: User) -> Reply {
    u.require_superuser()?;
    let mut tx = s.db.begin().await?;
    sqlx::query("DELETE FROM ai_config")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM summaries")
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO ai_audit VALUES(?,?,'disable')")
        .bind(now())
        .bind(&u.sub)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
pub async fn configured(s: &App) -> Result<Option<(Model, String)>> {
    type Row = (String, String, String, Vec<u8>, String);
    let Some((provider, model, endpoint, sealed, rev)) =
        sqlx::query_as::<_, Row>("SELECT provider,model,endpoint,sealed,revision FROM ai_config")
            .fetch_optional(&s.db)
            .await?
    else {
        return Ok(None);
    };
    let mut config = Config {
        provider,
        model,
        endpoint,
        key: String::new(),
    };
    config.key = s.vault.open(&config.context(), sealed)?;
    Ok(Some((config.client()?, rev)))
}
pub async fn probe(State(s): State<App>, u: User) -> Reply {
    u.require_superuser()?;
    let (model, _) = configured(&s)
        .await?
        .ok_or_else(|| Error::bad("请先保存配置"))?;
    let res = model
        .send(
            "Reply with OK.",
            Input::text("Test"),
            &Options::default()
                .allow_gateway_response()
                .max_tokens(128)
                .timeout(Duration::from_secs(25)),
            |_| async {},
        )
        .await
        .map_err(|_| Error::bad("连接测试失败，请核对服务地址、模型和密钥"))?;
    Ok(Json(json!({"ok":true,"streamed":res.streamed})))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credential_is_bound_to_destination() {
        let v = Vault::new(&[1; 32]).unwrap();
        let data = v.seal("provider-a", "test-value").unwrap();
        assert!(v.open("provider-b", data.clone()).is_err());
        assert_eq!(v.open("provider-a", data).unwrap(), "test-value");
    }
}
