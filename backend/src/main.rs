mod ai;
#[cfg(test)]
mod ai_contract;
mod answers;
mod archive;
mod auth;
mod author;
mod error;
mod export;
mod extract;
mod forms;
mod jobs;
mod pg;
mod process;
mod spec;
mod storage;
mod submit;
use auth::User;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use error::{Error, check};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    env,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tower_http::services::{ServeDir, ServeFile};

type Result<T> = std::result::Result<T, Error>;
type Reply = Result<Json<Value>>;
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}
fn id() -> String {
    format!("{:032x}", rand::random::<u128>())
}

struct Service {
    db: PgPool,
    iam: Option<auth::Iam>,
    origin: String,
    client: reqwest::Client,
    flows: std::sync::Mutex<auth::Flows>,
    vault: ai::Vault,
    objects: storage::Store,
    limits: forms::Limits,
    max_bytes: i64,
    wake: tokio::sync::Notify,
}
type App = Arc<Service>;

async fn guard(State(s): State<App>, r: Request, next: Next) -> Result<Response> {
    if !matches!(*r.method(), Method::GET | Method::HEAD)
        && (r
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            != Some(&s.origin)
            || r.headers().get("x-collect").is_none_or(|v| v != "1"))
    {
        return Err(Error::denied());
    }
    let mut reply = next.run(r).await;
    reply
        .headers_mut()
        .insert(header::CACHE_CONTROL, "private, no-store".parse().unwrap());
    Ok(reply)
}
async fn headers(r: Request, next: Next) -> Response {
    let mut response = next.run(r).await;
    let h = response.headers_mut();
    h.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    h.insert(header::X_FRAME_OPTIONS, "DENY".parse().unwrap());
    h.insert(header::REFERRER_POLICY, "no-referrer".parse().unwrap());
    h.insert(header::CONTENT_SECURITY_POLICY,"default-src 'self'; base-uri 'self'; frame-ancestors 'none'; object-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; form-action 'self'".parse().unwrap());
    h.entry(header::CACHE_CONTROL)
        .or_insert("no-cache".parse().unwrap());
    response
}
async fn health(State(s): State<App>) -> Reply {
    s.objects.check(0).await?;
    sqlx::query("SELECT 1 FROM forms LIMIT 1")
        .execute(&s.db)
        .await?;
    if let Some(iam) = &s.iam {
        tokio::try_join!(
            sqlx::query("SELECT collect.admin('')").execute(&iam.portal),
            sqlx::query("SELECT * FROM collect.session('','')").execute(&iam.identity)
        )?;
    }
    Ok(Json(json!({"ok":true,"version":env!("CARGO_PKG_VERSION")})))
}
fn router(s: App, web: &Path) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        .route("/login", get(auth::login))
        .route("/callback", get(auth::callback))
        .route("/logout", post(auth::logout))
        .route("/me", get(auth::me))
        .route("/forms/{id}/status", get(jobs::status))
        .route(
            "/forms/{id}/generate",
            post(jobs::generate).layer(DefaultBodyLimit::max(32 * 1024)),
        )
        .route(
            "/forms/{id}/suggest-layout",
            post(author::suggest_layout).layer(DefaultBodyLimit::max(32 * 1024)),
        )
        .route(
            "/responses/{id}",
            get(jobs::detail)
                .patch(jobs::edit)
                .layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .route("/exports/{id}", get(jobs::download))
        .route(
            "/suggest",
            post(author::suggest).layer(DefaultBodyLimit::max(96 * 1024)),
        )
        .route(
            "/preview",
            post(spec::preview).layer(DefaultBodyLimit::max(96 * 1024)),
        )
        .route(
            "/forms",
            get(forms::list)
                .post(forms::create)
                .layer(DefaultBodyLimit::max(96 * 1024)),
        )
        .route(
            "/forms/{id}",
            get(forms::source)
                .patch(forms::update)
                .delete(forms::delete)
                .layer(DefaultBodyLimit::max(2048)),
        )
        .route("/fill/{id}", get(forms::public))
        .route(
            "/fill/{id}/submit",
            post(submit::submit).layer(DefaultBodyLimit::max(
                (submit::TOTAL + submit::MIB) as usize,
            )),
        )
        .route(
            "/fill/{id}/unlock",
            post(forms::unlock).layer(DefaultBodyLimit::max(2048)),
        )
        .route(
            "/admin/ai",
            get(ai::current)
                .put(ai::save)
                .delete(ai::remove)
                .layer(DefaultBodyLimit::max(8192)),
        )
        .route("/admin/ai/test", post(ai::probe))
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(middleware::from_fn_with_state(s.clone(), guard));
    Router::new()
        .nest("/api", api)
        .fallback_service(ServeDir::new(web).fallback(ServeFile::new(web.join("index.html"))))
        .layer(middleware::from_fn(headers))
        .with_state(s)
}
async fn pg(name: &str) -> anyhow::Result<PgPool> {
    Ok(sqlx::postgres::PgPoolOptions::new()
        .max_connections(3)
        .acquire_timeout(Duration::from_secs(3))
        .connect(&env::var(name)?)
        .await?)
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if env::args().nth(1).as_deref() == Some("--health") {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(6))
            .build()?
            .get("http://127.0.0.1:8096/api/health")
            .send()
            .await?
            .error_for_status()?;
        return Ok(());
    }
    let dev = cfg!(debug_assertions) && env::var("COLLECT_DEV").as_deref() == Ok("1");
    let origin = if dev {
        let origin = env::var("COLLECT_ORIGIN").unwrap_or("http://127.0.0.1:4200".into());
        let url = reqwest::Url::parse(&origin)?;
        anyhow::ensure!(
            url.host_str() == Some("127.0.0.1") && url.origin().ascii_serialization() == origin
        );
        origin
    } else {
        "https://collect.shitpool.click".to_owned()
    };
    let iam = if dev {
        None
    } else {
        Some(auth::Iam {
            portal: pg("IAM_DB").await?,
            identity: pg("IDENTITY_DB").await?,
            secret: env::var("OIDC_SECRET")?,
        })
    };
    let dir = PathBuf::from(env::var("COLLECT_DATA").unwrap_or_else(|_| "data".into()));
    let web = PathBuf::from(
        env::var("COLLECT_WEB").unwrap_or_else(|_| "../frontend/dist/collect/browser".into()),
    );
    let s = Arc::new(Service {
        db: pg::open(dev).await?,
        iam,
        origin,
        client: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .build()?,
        flows: Default::default(),
        limits: Default::default(),
        max_bytes: env::var("COLLECT_QUOTA_BYTES")
            .unwrap_or_else(|_| "2147483648".into())
            .parse()?,
        wake: Default::default(),
        vault: ai::Vault::load(dev)?,
        objects: storage::Local::connect(
            &dir.join("objects"),
            if dev { 0 } else { 1024 * 1024 * 1024 },
        )
        .await?,
    });
    if env::args().nth(1).as_deref() == Some("--verify-storage") {
        ai::configured(&s)
            .await
            .map_err(|_| anyhow::anyhow!("Profile verification failed"))?;
        let plans = sqlx::query_scalar::<_, String>("SELECT plan FROM forms")
            .fetch_all(&s.db)
            .await?;
        for plan in &plans {
            spec::Plan::from_db(plan).map_err(|_| anyhow::anyhow!("Form verification failed"))?;
        }
        let records = sqlx::query_as::<_, process::Record>(
            "SELECT seq,submitted,answers,files,derived FROM responses",
        )
        .fetch_all(&s.db)
        .await?;
        let count = records.len();
        for record in records {
            for file in record
                .parse()
                .map_err(|_| anyhow::anyhow!("Response verification failed"))?
                .files
            {
                s.objects.open(&file.key).await?;
            }
        }
        for key in sqlx::query_scalar::<_, String>(
            "SELECT object_key FROM exports WHERE object_key IS NOT NULL",
        )
        .fetch_all(&s.db)
        .await?
        {
            s.objects
                .open(&storage::Key::try_from(key).map_err(anyhow::Error::msg)?)
                .await?;
        }
        println!(
            "Verified {} forms, {} responses, files and model configuration",
            plans.len(),
            count
        );
        return Ok(());
    }
    jobs::start(s.clone())
        .await
        .map_err(|_| anyhow::anyhow!("queue startup failed"))?;
    let cleaner = s.clone();
    tokio::spawn(async move {
        loop {
            if submit::clean(&cleaner).await.is_err() {
                eprintln!("cleanup deferred")
            }
            tokio::time::sleep(Duration::from_secs(60)).await
        }
    });
    let addr = if dev {
        "127.0.0.1:8096"
    } else {
        "0.0.0.0:8096"
    };
    println!("Maggot Collect on {addr}");
    axum::serve(tokio::net::TcpListener::bind(addr).await?, router(s, &web)).await?;
    Ok(())
}
