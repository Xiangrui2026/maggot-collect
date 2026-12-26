//! Only fixed stage labels and byte counts cross the progress channel.
use super::*;
use axum::response::{
    Sse,
    sse::{Event as Frame, KeepAlive},
};
use std::{convert::Infallible, future::Future};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

type Sender = mpsc::Sender<std::result::Result<Frame, Infallible>>;
#[derive(Clone)]
enum Sink {
    Browser(Sender),
    Job(SqlitePool, String, bool, String),
}
tokio::task_local! {static ACTIVE:Sink;}

pub async fn during<T>(
    s: &App,
    id: &str,
    export: bool,
    label: String,
    work: impl Future<Output = T>,
) -> T {
    ACTIVE
        .scope(Sink::Job(s.db.clone(), id.into(), export, label), work)
        .await
}

pub(super) async fn pulse(phase: &'static str, bytes: usize) {
    let Ok(sink) = ACTIVE.try_with(Clone::clone) else {
        return;
    };
    match sink {
        Sink::Browser(tx) => {
            let value = json!({"phase":phase,"bytes":bytes});
            let _ = tx.try_send(Ok(Frame::default().data(value.to_string())));
        }
        Sink::Job(db, id, export, label) => {
            let sql = if export {
                "UPDATE exports SET note=? WHERE id=? AND state='running'"
            } else {
                "UPDATE responses SET note=? WHERE id=? AND state='running'"
            };
            let mut note = format!("{label} · {phase}");
            if bytes > 0 {
                note.push_str(&format!(" · {bytes} 字节"));
            }
            let _ = sqlx::query(sql).bind(note).bind(id).execute(&db).await;
        }
    }
}

pub async fn live(
    headers: HeaderMap,
    work: impl Future<Output = Reply> + Send + 'static,
) -> Result<Response> {
    if headers.get(header::ACCEPT).and_then(|v| v.to_str().ok()) != Some("text/event-stream") {
        return work.await.map(IntoResponse::into_response);
    }
    let (tx, rx) = mpsc::channel(16);
    tokio::spawn(async move {
        let result = tokio::select! {
            _=tx.closed()=>return,
            result=ACTIVE.scope(Sink::Browser(tx.clone()),work)=>result,
        };
        let last = match result {
            Ok(Json(value)) => json!({"result":value}),
            Err(err) => json!({"error":err.1,"status":err.0.as_u16()}),
        };
        let _ = tx.send(Ok(Frame::default().data(last.to_string()))).await;
    });
    Ok(Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(10)))
        .into_response())
}
