//! The credential never leaves this module. Saved metadata is authenticated with it.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use multi_llm_lib::{Event, Fallback, Input, Model, Options, Received, Thinking, Unsupported};
mod progress;
pub use progress::{during, live};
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
    #[serde(default)]
    thinking: Option<String>,
}
impl Config {
    fn context(&self) -> String {
        json!([self.provider, self.model, self.endpoint]).to_string()
    }
    fn client(&self) -> Result<Client> {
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
        let model = Model::new(
            &self.provider,
            self.model.trim(),
            &self.key,
            self.endpoint.trim(),
        )
        .map_err(|_| {
            Error::bad("模型名称或服务地址无效。自定义服务须使用公网 HTTPS 域名和标准端口")
        })?;
        let level = level(&self.provider, self.thinking.as_deref())?;
        Ok(Client {
            model,
            provider: self.provider.clone(),
            level,
        })
    }
}
fn level(provider: &str, level: Option<&str>) -> Result<Thinking> {
    let value = level.unwrap_or(if provider == "deepseek" {
        "off"
    } else {
        "default"
    });
    serde_json::from_value(json!(value)).map_err(|_| Error::bad("请选择有效的思考强度"))
}

pub(crate) struct Client {
    model: Model,
    provider: String,
    level: Thinking,
}
impl Client {
    #[cfg(test)]
    pub(crate) fn fixture(model: Model) -> Self {
        Self {
            model,
            provider: "openai".into(),
            level: Thinking::High,
        }
    }

    fn options(&self, structured: bool, visible: u32) -> Options {
        let active = !matches!(self.level, Thinking::Default | Thinking::Off);
        // Keep the existing output allowance separate from the reasoning budget.
        let mut options = Options::default()
            .allow_gateway_response()
            .thinking(self.level)
            .allow_fallback(Fallback::compatible())
            .max_tokens(visible + if active { 8192 } else { 0 })
            .idle_timeout(Duration::from_secs(240))
            .timeout(Duration::from_secs(540));
        if structured && (self.provider == "openai" || (self.provider == "deepseek" && !active)) {
            options = options.json_object();
        }
        options
    }

    pub(crate) async fn request(
        &self,
        system: &str,
        body: String,
        structured: bool,
        visible: u32,
    ) -> Result<Received> {
        let mut last: Option<(&str, std::time::Instant)> = None;
        self.model
            .send(
                system,
                Input::text(body),
                &self.options(structured, visible),
                |event| {
                    let (phase, bytes) = match event {
                        Event::Waiting => ("等待模型响应", 0),
                        Event::Thinking { bytes } => ("模型正在思考", bytes),
                        Event::Receiving { bytes, .. } => ("正在接收结果", bytes),
                        Event::Degraded {
                            feature: Unsupported::Thinking,
                        } => ("不支持此强度，改用模型默认设置", 0),
                        Event::Degraded { .. } => ("等待非流式回复", 0),
                        _ => ("", 0),
                    };
                    let emit = !phase.is_empty()
                        && last.is_none_or(|(prev, t)| {
                            prev != phase || t.elapsed() >= Duration::from_secs(2)
                        });
                    if emit {
                        last = Some((phase, std::time::Instant::now()));
                    }
                    async move {
                        if emit {
                            progress::pulse(phase, bytes).await;
                        }
                    }
                },
            )
            .await
            .map_err(|e| Error::bad(e.message))
    }
}
pub async fn current(State(s): State<App>, u: User) -> Reply {
    u.require_superuser()?;
    type Public = (String, String, String, Option<String>);
    let row: Option<Public> =
        sqlx::query_as("SELECT provider,model,endpoint,thinking FROM ai_config")
            .fetch_optional(&s.db)
            .await?;
    let config = if let Some((provider, model, endpoint, thinking)) = row {
        json!({"provider":provider,"model":model,"endpoint":endpoint,"thinking":level(&provider,thinking.as_deref())?})
    } else {
        Value::Null
    };
    Ok(Json(json!({"config":config})))
}
pub async fn save(State(s): State<App>, u: User, Json(c): Json<Config>) -> Reply {
    u.require_superuser()?;
    level(&c.provider, c.thinking.as_deref())?;
    let mut tx = pg::write(&s.db).await?;
    let action = if c.key.is_empty() {
        // A preference change must never redirect or even decrypt a saved key.
        check(c.thinking.is_some(), "请填写有效的 API Key")?;
        let changed=sqlx::query("UPDATE ai_config SET thinking=$1,revision=$2 WHERE provider=$3 AND model=$4 AND endpoint=$5")
            .bind(&c.thinking).bind(id()).bind(&c.provider).bind(&c.model).bind(&c.endpoint)
            .execute(&mut *tx).await?.rows_affected();
        check(changed == 1, "更改模型或地址时请重新输入 API Key")?;
        "thinking"
    } else {
        c.client()?;
        let sealed = s.vault.seal(&c.context(), &c.key)?;
        sqlx::query("INSERT INTO ai_config(id,provider,model,endpoint,sealed,revision,thinking) VALUES(1,$1,$2,$3,$4,$5,$6) ON CONFLICT(id) DO UPDATE SET (provider,model,endpoint,sealed,revision,thinking)=(excluded.provider,excluded.model,excluded.endpoint,excluded.sealed,excluded.revision,excluded.thinking)")
            .bind(&c.provider).bind(&c.model).bind(&c.endpoint).bind(sealed).bind(id()).bind(&c.thinking).execute(&mut *tx).await?;
        "save"
    };
    sqlx::query("INSERT INTO ai_audit VALUES($1,$2,$3)")
        .bind(now())
        .bind(&u.sub)
        .bind(action)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
pub async fn remove(State(s): State<App>, u: User) -> Reply {
    u.require_superuser()?;
    let mut tx = pg::write(&s.db).await?;
    sqlx::query("DELETE FROM ai_config")
        .execute(&mut *tx)
        .await?;

    sqlx::query("INSERT INTO ai_audit VALUES($1,$2,'disable')")
        .bind(now())
        .bind(&u.sub)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
pub async fn configured(s: &App) -> Result<Option<(Client, String)>> {
    type Row = (String, String, String, Vec<u8>, String, Option<String>);
    let Some((provider, model, endpoint, sealed, rev, thinking)) = sqlx::query_as::<_, Row>(
        "SELECT provider,model,endpoint,sealed,revision,thinking FROM ai_config",
    )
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
        thinking,
    };
    config.key = s.vault.open(&config.context(), sealed)?;
    Ok(Some((config.client()?, rev)))
}
pub async fn probe(State(s): State<App>, u: User, headers: HeaderMap) -> Result<Response> {
    u.require_superuser()?;
    let (model, _) = configured(&s)
        .await?
        .ok_or_else(|| Error::bad("请先保存配置"))?;
    live(headers,async move{
        let res=model.request("Reply with OK.","Test".into(),false,128).await?;
        Ok(Json(json!({"ok":true,"streamed":res.streamed,"thinkingFallback":res.degraded.contains(&Unsupported::Thinking)})))
    }).await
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
