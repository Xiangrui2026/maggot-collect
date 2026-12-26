//! Single-instance durable worker. The queue lives in PostgreSQL so work resumes
//! after a deploy. Only one expensive job runs at a time on the small VPS.
use super::*;
use crate::{process::Derived, spec::Plan};
use axum::extract::Path;
use serde::{Deserialize, Serialize};
use tokio_util::io::ReaderStream;

#[derive(Serialize, sqlx::FromRow)]
struct Item {
    id: String,
    seq: i64,
    submitted: i64,
    bytes: i64,
    state: String,
    progress: i64,
    note: String,
}
#[derive(Serialize, sqlx::FromRow)]
pub struct Export {
    pub id: String,
    pub upto: i64,
    pub created: i64,
    pub state: String,
    pub progress: i64,
    pub note: String,
    pub bytes: Option<i64>,
    pub stale: bool,
}
pub async fn status(State(s): State<App>, u: User, Path(id): Path<String>) -> Reply {
    let (title, active, plan, protected): (String, bool, String, bool) = sqlx::query_as(
        "SELECT title,active,plan,password_hash<>'' FROM forms WHERE id=$1 AND owner=$2",
    )
    .bind(&id)
    .bind(u.sub)
    .fetch_one(&s.db)
    .await?;
    let rows=sqlx::query_as::<_,Item>("SELECT id,seq,submitted,bytes,state,progress,note FROM responses WHERE form=$1 ORDER BY seq DESC").bind(&id).fetch_all(&s.db).await?;
    let exports=sqlx::query_as::<_,Export>(
        "SELECT id,upto,created,state,progress,note,bytes,stale FROM exports WHERE form=$1
         AND (state='done' OR sort_id IN (SELECT sort_id FROM exports WHERE form=$1 ORDER BY sort_id DESC LIMIT 10))
         ORDER BY sort_id DESC"
    ).bind(&id).fetch_all(&s.db).await?;
    let p = Plan::from_db(&plan)?;
    Ok(Json(
        json!({"title":title,"active":active,"protected":protected,"rows":rows,"exports":exports,"targets":p.targets().collect::<Vec<_>>(),"ai":p.ai_fields()}),
    ))
}
pub async fn detail(State(s): State<App>, u: User, Path(id): Path<String>) -> Reply {
    let r=sqlx::query_as::<_,process::Record>("SELECT seq,submitted,answers,files,derived FROM responses r JOIN forms f ON r.form=f.id WHERE r.id=$1 AND f.owner=$2")
        .bind(&id).bind(u.sub).fetch_one(&s.db).await?.parse()?;
    let info: String = sqlx::query_scalar("SELECT evidence FROM responses WHERE id=$1")
        .bind(&id)
        .fetch_one(&s.db)
        .await?;
    let evidence: Value = serde_json::from_str(&info).unwrap_or_else(|_| json!({}));
    let fields = r
        .answers
        .into_iter()
        .map(|(k, v)| (k, v.text))
        .collect::<Derived>();
    Ok(Json(
        json!({"seq":r.seq,"answers":fields,"derived":r.derived,"evidence":evidence}),
    ))
}
#[derive(Deserialize)]
pub struct Edit {
    values: Option<Derived>,
}
pub async fn edit(
    State(s): State<App>,
    u: User,
    Path(id): Path<String>,
    Json(edit): Json<Edit>,
) -> Reply {
    let mut tx = pg::write(&s.db).await?;
    let (plan,state,form,seq,derived):(String,String,String,i64,String)=sqlx::query_as("SELECT f.plan,r.state,r.form,r.seq,r.derived FROM forms f JOIN responses r ON f.id=r.form WHERE f.owner=$1 AND r.id=$2")
        .bind(&u.sub).bind(&id).fetch_one(&mut *tx).await?;
    let busy: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM exports WHERE form=$1 AND state IN ('running','queued'))",
    )
    .bind(&form)
    .fetch_one(&mut *tx)
    .await?;
    check(!busy, "生成结果期间不能修改答卷")?;
    if let Some(values) = edit.values {
        check(
            matches!(state.as_str(), "review" | "done"),
            "请等待处理完成",
        )?;
        let p = Plan::from_db(&plan)?;
        check(
            !values.is_empty()
                && values.len() == p.targets().count()
                && p.targets()
                    .all(|key| values.get(key).is_some_and(|v| process::valid_value(v))),
            "请完整填写每个待核对的列，每列最多 300 字",
        )?;
        let revised = json!(values).to_string();
        if derived != revised {
            sqlx::query(
                "UPDATE exports SET stale=true WHERE form=$1 AND state='done' AND upto>=$2",
            )
            .bind(&form)
            .bind(seq)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query(
            "UPDATE responses SET derived=$1,evidence='{}',state='done',progress=100,note='已人工核对' WHERE id=$2",
        )
        .bind(revised)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    } else {
        check(
            matches!(state.as_str(), "failed" | "review"),
            "该任务无需重试",
        )?;
        s.limits.rate.check(format!("retry:{}", u.sub), 20)?;
        sqlx::query("UPDATE responses SET state='queued',progress=0,note='' WHERE id=$1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    s.wake.notify_one();
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
pub struct Generate {
    prompt: String,
    close: bool,
    expected: i64,
    #[serde(default)]
    skip_ai: bool,
    layout: Option<String>,
}
pub async fn generate(
    State(s): State<App>,
    u: User,
    Path(form): Path<String>,
    Json(d): Json<Generate>,
) -> Reply {
    s.limits.rate.check(format!("generate:{}", u.sub), 10)?;
    let prompt = d.prompt.trim();
    check(prompt.chars().count() <= 1000, "附加提示词最多 1000 字")?;
    let mut tx = pg::write(&s.db).await?;
    let raw: String = sqlx::query_scalar("SELECT plan FROM forms WHERE id=$1 AND owner=$2")
        .bind(&form)
        .bind(u.sub)
        .fetch_one(&mut *tx)
        .await?;
    let mut plan = Plan::from_db(&raw)?;
    if let Some(layout) = &d.layout {
        plan = plan.with_layout(layout)?;
    }
    if d.skip_ai {
        check(prompt.is_empty(), "跳过智能汇总时请留空附加提示词")?;
        plan.ai = None;
    }
    if !prompt.is_empty() || plan.ai.is_some() {
        let ready: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM ai_config)")
            .fetch_one(&mut *tx)
            .await?;
        check(ready, "尚未配置 AI，可勾选跳过智能汇总，直接打包")?;
    }
    let (count, done): (i64, i64) = sqlx::query_as(
        "SELECT count(*),count(*) FILTER (WHERE state='done') FROM responses WHERE form=$1",
    )
    .bind(&form)
    .fetch_one(&mut *tx)
    .await?;
    check(count == d.expected, "已有新答卷，请确认最新数量后重新生成")?;
    check(
        done > 0 && done == count,
        "请先等待所有提交处理完毕，并完成待核对项",
    )?;
    let id = id();
    let result = sqlx::query(
        "INSERT INTO exports(id,form,upto,prompt,created,snapshot) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING",
    )
    .bind(&id)
    .bind(&form)
    .bind(count)
    .bind(prompt)
    .bind(now())
    .bind(json!(plan).to_string())
    .execute(&mut *tx)
    .await?;
    check(result.rows_affected() == 1, "正在生成，请稍候")?;
    if d.close {
        sqlx::query("UPDATE forms SET active=false WHERE id=$1")
            .bind(&form)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM tickets WHERE form=$1")
            .bind(&form)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    s.wake.notify_one();
    Ok(Json(json!({"id":id})))
}
pub async fn download(State(s): State<App>, u: User, Path(id): Path<String>) -> Result<Response> {
    let (key,bytes,title):(String,i64,String)=sqlx::query_as("SELECT x.object_key,x.bytes,f.title FROM exports x JOIN forms f ON f.id=x.form WHERE x.id=$1 AND f.owner=$2 AND state='done'")
        .bind(id).bind(u.sub).fetch_one(&s.db).await?;
    let reader = s
        .objects
        .open(&storage::Key::try_from(key).map_err(|_| Error::missing())?)
        .await?;
    let name = title
        .bytes()
        .map(|b| format!("%{b:02X}"))
        .collect::<String>();
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_owned()),
            (header::CONTENT_LENGTH, bytes.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"collection.zip\"; filename*=UTF-8''{name}.zip"),
            ),
        ],
        axum::body::Body::from_stream(ReaderStream::with_capacity(reader, 128 * 1024)),
    )
        .into_response())
}
async fn next(s: &App) -> Result<bool> {
    let item:Option<(String,bool)>=sqlx::query_as("SELECT id,export FROM (SELECT id,false AS export,submitted AS ts FROM responses WHERE state='queued' UNION ALL SELECT id,true,created FROM exports WHERE state='queued') ORDER BY ts LIMIT 1").fetch_optional(&s.db).await?;
    let Some((id, export)) = item else {
        return Ok(false);
    };
    let table = if export { "exports" } else { "responses" };
    sqlx::query(&format!(
        "UPDATE {table} SET state='running',progress=5,note='准备处理' WHERE id=$1"
    ))
    .bind(&id)
    .execute(&s.db)
    .await?;
    let app = s.clone();
    let key = id.clone();
    let result = tokio::spawn(async move {
        if export {
            crate::export::handle(&app, &key).await
        } else {
            crate::process::handle(&app, &key).await
        }
    })
    .await
    .unwrap_or_else(|_| Err(Error::unavailable("处理意外中断，请重试")));
    if let Err(e) = result {
        sqlx::query(&format!(
            "UPDATE {table} SET state='failed',note=$1 WHERE id=$2 AND state='running'"
        ))
        .bind(e.1)
        .bind(&id)
        .execute(&s.db)
        .await?;
    }
    Ok(true)
}
pub async fn start(s: App) -> Result<()> {
    process::recover_reviews(&s).await?;
    for table in ["responses", "exports"] {
        sqlx::query(&format!(
            "UPDATE {table} SET state='queued',progress=0,note='等待恢复' WHERE state='running'"
        ))
        .execute(&s.db)
        .await?;
    }
    tokio::spawn(async move {
        loop {
            match next(&s).await {
                Ok(true) => continue,
                Ok(false) => {
                    let _ = tokio::time::timeout(Duration::from_secs(15), s.wake.notified()).await;
                }
                Err(_) => tokio::time::sleep(Duration::from_secs(5)).await,
            }
        }
    });
    Ok(())
}
