use laravel::config::Section;
use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;

use crate::config::Wiretap;
use crate::ingest::same_secret;

/// Lets a request through only with `Authorization: Bearer <WIRETAP_PASSWORD>`, when a password
/// is set. Without one the server listens on 127.0.0.1 only.
#[middleware]
pub async fn require_password(config: Section<Wiretap>, request: Request, next: Next) -> Response {
    let Some(password) = config.password.as_deref().filter(|password| !password.is_empty()) else {
        return next.run(request).await;
    };
    let given = request.bearer_token().unwrap_or_default();
    if !same_secret(given.as_bytes(), password.as_bytes()) {
        return Json(serde_json::json!({ "message": "Unauthenticated." }))
            .with_status(StatusCode::UNAUTHORIZED)
            .with_header("www-authenticate", "Bearer");
    }

    next.run(request).await
}
