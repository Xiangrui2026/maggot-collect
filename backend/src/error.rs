use super::*;
#[derive(Debug)]
pub struct Error(pub StatusCode, pub String);
impl Error {
    pub fn new(code: StatusCode, msg: impl Into<String>) -> Self {
        Self(code, msg.into())
    }
    pub fn bad(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, msg)
    }
    pub fn denied() -> Self {
        Self::new(StatusCode::FORBIDDEN, "没有操作权限")
    }
    pub fn login() -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "请登录后继续")
    }
    pub fn missing() -> Self {
        Self::new(StatusCode::NOT_FOUND, "收集器不存在或无权访问")
    }
    pub fn unavailable(msg: &str) -> Self {
        Self::new(StatusCode::SERVICE_UNAVAILABLE, msg)
    }
    pub fn busy() -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "当前操作过于频繁，请稍后再试",
        )
    }
    pub fn too_large() -> Self {
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "单个文件不得超过 100 MiB，每次提交最多 500 MiB",
        )
    }
}
impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        if matches!(e, sqlx::Error::RowNotFound) {
            return Self::missing();
        }
        eprintln!(
            "database operation failed: {:?}",
            e.as_database_error().and_then(|d| d.code())
        );
        Self::unavailable("数据库暂时不可用")
    }
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        eprintln!("storage error: {:?}", e.kind());
        Self::unavailable("存储暂时不可用，请稍后重试")
    }
}
impl From<tokio::task::JoinError> for Error {
    fn from(_: tokio::task::JoinError) -> Self {
        Self::unavailable("处理任务中断，请重试")
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}
pub fn check(ok: bool, msg: impl Into<String>) -> Result<()> {
    if ok { Ok(()) } else { Err(Error::bad(msg)) }
}
