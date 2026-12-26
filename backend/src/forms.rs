use super::*;
use crate::spec::Plan;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axum::extract::Path;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Mutex};
use tokio::sync::Semaphore;
#[derive(Default)]
pub struct Rate(Mutex<HashMap<String, (i64, u32)>>);
impl Rate {
    pub fn check(&self, key: String, max: u32) -> Result<()> {
        let mut map = self.0.lock().unwrap();
        let at = now();
        if map.len() >= 4096 {
            map.retain(|_, (until, _)| *until > at);
            if map.len() >= 4096 && !map.contains_key(&key) {
                return Err(Error::busy());
            }
        }
        let (until, n) = map.entry(key).or_default();
        if *until <= at {
            *until = at + 60;
            *n = 0
        }
        if *n >= max {
            return Err(Error::busy());
        }
        *n += 1;
        Ok(())
    }
}
pub struct Limits {
    pub passwords: Arc<Semaphore>,
    pub uploads: Semaphore,
    pub rate: Rate,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            passwords: Arc::new(Semaphore::new(2)),
            uploads: Semaphore::new(4),
            rate: Rate::default(),
        }
    }
}
#[derive(Deserialize)]
pub struct Create {
    title: String,
    content: String,
    output: String,
    #[serde(default)]
    password: String,
}
#[derive(Deserialize)]
pub struct Password {
    #[serde(default)]
    password: String,
}
async fn hash(s: &App, password: String) -> Result<String> {
    if password.is_empty() {
        return Ok(String::new());
    }
    check(
        (4..=128).contains(&password.chars().count()) && password.trim() == password,
        "填写密码须为 4–128 个字符，首尾不能有空格",
    )?;
    let permit = s
        .limits
        .passwords
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error::busy())?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        Argon2::default()
            .hash_password(
                password.as_bytes(),
                &SaltString::generate(&mut rand::rngs::OsRng),
            )
            .map(|h| h.to_string())
            .map_err(|_| Error::unavailable("暂时无法保存密码"))
    })
    .await?
}
pub async fn create(State(s): State<App>, u: User, Json(d): Json<Create>) -> Reply {
    s.limits.rate.check(format!("publish:{}", u.sub), 10)?;
    let title = d.title.trim();
    check(
        (1..=80).contains(&title.chars().count()) && !title.chars().any(char::is_control),
        "标题须为 1–80 个字符",
    )?;
    let plan = Plan::parse(&d.content, &d.output)?;
    let hash = hash(&s, d.password).await?;
    let id = id();
    let res=sqlx::query("INSERT INTO forms(id,owner,title,content,output,plan,password_hash,created) SELECT $1,$2,$3,$4,$5,$6,$7,$8 WHERE (SELECT count(*) FROM forms WHERE owner=$9)<100")
        .bind(&id).bind(&u.sub).bind(title).bind(d.content).bind(d.output).bind(json!(plan).to_string()).bind(hash).bind(now()).bind(&u.sub).execute(&s.db).await?;
    check(res.rows_affected() == 1, "最多可同时保留 100 个收集器")?;
    Ok(Json(json!({"id":id})))
}
#[derive(Serialize, sqlx::FromRow)]
struct Info {
    id: String,
    title: String,
    active: bool,
    created: i64,
    count: i64,
    bytes: i64,
    last: Option<i64>,
}
pub async fn list(State(s): State<App>, u: User) -> Reply {
    let items=sqlx::query_as::<_,Info>(
        "SELECT f.id,title,active,created,count(r.id) AS count,coalesce(sum(r.bytes)::bigint,0) AS bytes,max(r.submitted) AS last
        FROM forms f LEFT JOIN responses r ON f.id=r.form WHERE owner=$1 GROUP BY f.id ORDER BY created DESC")
        .bind(u.sub).fetch_all(&s.db).await?;
    Ok(Json(json!({"items":items})))
}
pub async fn source(State(s): State<App>, u: User, Path(id): Path<String>) -> Reply {
    let (title, content, output): (String, String, String) =
        sqlx::query_as("SELECT title,content,output FROM forms WHERE id=$1 AND owner=$2")
            .bind(id)
            .bind(u.sub)
            .fetch_one(&s.db)
            .await?;
    Ok(Json(
        json!({"title":title,"content":content,"output":output,"layout":spec::layout_text(&output)}),
    ))
}
#[derive(Deserialize)]
pub struct Update {
    active: bool,
    password: Option<String>,
}
pub async fn update(
    State(s): State<App>,
    u: User,
    Path(id): Path<String>,
    Json(d): Json<Update>,
) -> Reply {
    let hash = match d.password {
        Some(p) => Some(hash(&s, p).await?),
        None => None,
    };
    let mut tx = pg::write(&s.db).await?;
    let res = sqlx::query(
        "UPDATE forms SET active=$1,password_hash=coalesce($2,password_hash) WHERE id=$3 AND owner=$4",
    )
    .bind(d.active)
    .bind(hash)
    .bind(&id)
    .bind(u.sub)
    .execute(&mut *tx)
    .await?;
    if res.rows_affected() == 0 {
        return Err(Error::missing());
    }
    sqlx::query("DELETE FROM tickets WHERE form=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
pub async fn delete(State(s): State<App>, u: User, Path(id): Path<String>) -> Reply {
    // Queue cleanup atomically. A failed object deletion is retried by the worker.
    let mut tx = pg::write(&s.db).await?;
    sqlx::query("INSERT INTO garbage(object_key,after) SELECT j.value->>'key',$1 FROM responses r JOIN forms f ON f.id=r.form,json_array_elements(r.files::json) j WHERE f.id=$2 AND f.owner=$3")
        .bind(now()).bind(&id).bind(&u.sub).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO garbage(object_key,after) SELECT object_key,$1 FROM exports x JOIN forms f ON f.id=x.form WHERE f.id=$2 AND f.owner=$3 AND object_key IS NOT NULL")
        .bind(now()).bind(&id).bind(&u.sub).execute(&mut *tx).await?;
    let res = sqlx::query("DELETE FROM forms WHERE id=$1 AND owner=$2")
        .bind(id)
        .bind(u.sub)
        .execute(&mut *tx)
        .await?;
    if res.rows_affected() == 0 {
        return Err(Error::missing());
    }
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
pub async fn public(State(s): State<App>, Path(id): Path<String>) -> Reply {
    let (title, active, protected): (String, bool, bool) =
        sqlx::query_as("SELECT title,active,password_hash<>'' FROM forms WHERE id=$1")
            .bind(id)
            .fetch_one(&s.db)
            .await?;
    Ok(Json(
        json!({"title":title,"active":active,"protected":protected}),
    ))
}
pub async fn unlock(
    State(s): State<App>,
    Path(id): Path<String>,
    h: HeaderMap,
    Json(d): Json<Password>,
) -> Reply {
    let address = h
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.rsplit(',').next())
        .unwrap_or("local")
        .trim();

    let (hash, plan): (String, String) =
        sqlx::query_as("SELECT password_hash,plan FROM forms WHERE id=$1 AND active")
            .bind(&id)
            .fetch_one(&s.db)
            .await?;
    if hash.is_empty() {
        s.limits.rate.check(format!("open:{id}:{address}"), 120)?;
    } else {
        s.limits.rate.check(format!("attempt:{id}:{address}"), 30)?;
        let permit = s
            .limits
            .passwords
            .clone()
            .try_acquire_owned()
            .map_err(|_| Error::busy())?;
        let old = hash.clone();
        let valid = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            PasswordHash::new(&old).is_ok_and(|p| {
                Argon2::default()
                    .verify_password(d.password.as_bytes(), &p)
                    .is_ok()
            })
        })
        .await?;
        if !valid {
            s.limits.rate.check(format!("unlock:{id}:{address}"), 10)?;
            return Err(Error::new(StatusCode::FORBIDDEN, "填写密码不正确，请重试"));
        }
    }
    let plan = Plan::from_db(&plan)?;
    let token = auth::random();
    let res = sqlx::query(
        "INSERT INTO tickets SELECT $1,id,$2 FROM forms WHERE id=$3 AND active AND password_hash=$4",
    )
    .bind(auth::digest(&token))
    .bind(now() + 7200)
    .bind(id)
    .bind(hash)
    .execute(&s.db)
    .await?;
    check(res.rows_affected() == 1, "收集器状态已变更，请刷新")?;
    Ok(Json(
        json!({"token":token,"blocks":plan.blocks,"aiFields":plan.disclosures()}),
    ))
}
