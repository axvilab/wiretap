use laravel::http::File;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_duckdb as duck;
use serde::Serialize;
use serde_json::Value;

use crate::mail::{self, Attachment, RAW_FILE};
use crate::telemetry::Mail;

#[laravel::query]
pub struct ListQuery {
    #[default = 50]
    #[validate(min_value(1), max_value(500))]
    limit: u32,
}

/// A mail in the list: who, to whom, what about, without the bodies.
#[derive(Serialize, duck::FromRow)]
pub struct Summary {
    pub id: String,
    pub trace_id: Option<String>,
    pub from: String,
    pub to: Value,
    pub subject: String,
    pub attachments: Value,
    pub size: Option<i64>,
    pub sent_at: Timestamp,
}

/// The newest mails, newest first.
pub async fn index(Query(query): Query<ListQuery>) -> laravel::Result<Json<Vec<Summary>>> {
    let limit = query.limit;
    let mails = duck::query!(
        r#"SELECT id, trace_id, "from", "to", subject, attachments, size, sent_at
           FROM mails ORDER BY sent_at DESC LIMIT {limit}"#
    )
    .select_as::<Summary>()
    .await?;

    Ok(Json(mails))
}

/// A mail with its headers, text and HTML. The HTML is data in the JSON, never a page.
pub async fn show(Params(id): Params<String>) -> laravel::Result<Json<Mail>> {
    Ok(Json(find(&id).await?))
}

/// The raw message, as an `.eml` file.
pub async fn raw(Params(id): Params<String>) -> laravel::Result<File> {
    let mail = find(&id).await?;
    let path = folder(&mail).join(RAW_FILE);
    if !path.is_file() {
        laravel::abort!(404);
    }

    Ok(File::download(path)
        .name(format!("{}.eml", mail.id))
        .content_type("message/rfc822")
        .with_header("x-content-type-options", "nosniff"))
}

/// The `n`th attachment, from 0, always as a download.
pub async fn attachment(Params((id, n)): Params<(String, usize)>) -> laravel::Result<File> {
    let mail = find(&id).await?;
    let attachments: Vec<Attachment> = serde_json::from_value(mail.attachments.clone()).unwrap_or_default();
    let Some(attachment) = attachments.get(n) else {
        laravel::abort!(404);
    };
    let path = folder(&mail).join(n.to_string());
    if !path.is_file() {
        laravel::abort!(404);
    }

    Ok(File::download(path)
        .name(attachment.name.clone())
        .content_type(safe_content_type(&attachment.content_type))
        .with_header("x-content-type-options", "nosniff"))
}

async fn find(id: &str) -> laravel::Result<Mail> {
    if !mail::is_id(id) {
        laravel::abort!(404);
    }
    let Some(mail) = duck::query!("SELECT * FROM mails WHERE id = {id}")
        .select_one_as::<Mail>()
        .await?
    else {
        laravel::abort!(404);
    };
    Ok(mail)
}

fn folder(mail: &Mail) -> std::path::PathBuf {
    mail::directory().join(&mail.id)
}

/// The attachment's own type when a browser can't run it, otherwise `application/octet-stream`.
fn safe_content_type(given: &str) -> &'static str {
    const SAFE: [&str; 11] = [
        "application/pdf",
        "application/zip",
        "application/json",
        "message/rfc822",
        "text/plain",
        "text/csv",
        "text/calendar",
        "image/png",
        "image/jpeg",
        "image/gif",
        "image/webp",
    ];
    let given = given.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    SAFE.into_iter()
        .find(|safe| *safe == given)
        .unwrap_or("application/octet-stream")
}

#[cfg(test)]
mod tests {
    use super::safe_content_type;

    #[test]
    fn only_types_a_browser_cannot_run_are_kept() {
        assert_eq!(safe_content_type("application/pdf"), "application/pdf");
        assert_eq!(safe_content_type("Image/PNG; name=a.png"), "image/png");
        assert_eq!(safe_content_type("text/html"), "application/octet-stream");
        assert_eq!(safe_content_type("image/svg+xml"), "application/octet-stream");
        assert_eq!(safe_content_type(""), "application/octet-stream");
    }
}
