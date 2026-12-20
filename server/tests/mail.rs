use std::path::PathBuf;

use app::ingest::{Format, Item, buffer};
use app::mail::{Settings, session};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const ORDER: &str = concat!(
    "From: Shop <shop@example.com>\r\n",
    "To: ann@example.com\r\n",
    "Cc: carol@example.com\r\n",
    "Subject: Your order\r\n",
    "X-Wiretap-Trace: 4bf92f3577b34da6a3ce929d0e0e4736\r\n",
    "Content-Type: multipart/mixed; boundary=\"b\"\r\n",
    "\r\n",
    "--b\r\n",
    "Content-Type: text/plain\r\n",
    "\r\n",
    "Thanks.\r\n",
    "..a line that starts with a dot\r\n",
    "--b\r\n",
    "Content-Type: text/csv; name=\"items.csv\"\r\n",
    "Content-Disposition: attachment; filename=\"items.csv\"\r\n",
    "Content-Transfer-Encoding: base64\r\n",
    "\r\n",
    "aWQsbmFtZQoxLGJvb2sK\r\n",
    "--b--\r\n",
);

/// A test application whose caught mail goes to a temporary directory.
fn with_mail_dir() -> Application {
    let spool = tempfile::tempdir().unwrap().keep();
    let mail = tempfile::tempdir().unwrap().keep();
    app::testing::configure()
        .with_env("WIRETAP_SPOOL_PATH", spool.to_string_lossy().into_owned())
        .with_env("WIRETAP_MAIL_PATH", mail.to_string_lossy().into_owned())
        .create()
}

fn settings(max_size: usize) -> Settings {
    Settings {
        max_size,
        directory: app::mail::directory(),
    }
}

/// Sends the client's lines in one go and returns what the server answered until it closed.
async fn converse(settings: Settings, client_says: &str) -> String {
    let (mut client, mut server) = tokio::io::duplex(1 << 20);
    let serving = laravel::task::spawn(async move { session(&mut server, &settings).await });
    client.write_all(client_says.as_bytes()).await.unwrap();
    let mut answers = String::new();
    client.read_to_string(&mut answers).await.unwrap();
    serving.await.unwrap().unwrap();
    answers
}

fn sending(message: &str, recipients: &[&str]) -> String {
    let mut script = String::from("EHLO app.test\r\nAUTH PLAIN AHVzZXIAcGFzcw==\r\nMAIL FROM:<shop@example.com>\r\n");
    for recipient in recipients {
        script.push_str(&format!("RCPT TO:<{recipient}>\r\n"));
    }
    script.push_str("DATA\r\n");
    script.push_str(message);
    script.push_str(".\r\nQUIT\r\n");
    script
}

fn queued_id(answers: &str) -> String {
    answers
        .lines()
        .find_map(|line| line.strip_prefix("250 2.0.0 Ok: queued as "))
        .unwrap_or_else(|| panic!("no mail was queued: {answers}"))
        .to_owned()
}

#[laravel::test(app = with_mail_dir)]
async fn a_caught_mail_is_stored_with_its_files(app: Application) {
    let answers = converse(
        settings(1_000_000),
        &sending(ORDER, &["ann@example.com", "carol@example.com", "hidden@example.com"]),
    )
    .await;
    assert!(answers.starts_with("220 "), "{answers}");
    assert!(answers.contains("250-SIZE 1000000"), "{answers}");
    assert!(answers.contains("235 2.7.0"), "{answers}");
    assert!(answers.trim_end().ends_with("221 2.0.0 Bye"), "{answers}");
    let id = queued_id(&answers);

    app.get("/api/mails").await.assert_ok().assert_json(json!([{
        "id": id, "from": "shop@example.com", "to": ["ann@example.com"], "subject": "Your order",
        "trace_id": "4bf92f3577b34da6a3ce929d0e0e4736",
        "attachments": [{"name": "items.csv", "content_type": "text/csv", "size": 15, "inline": false}]
    }]));

    let detail = app.get(format!("/api/mails/{id}")).await;
    detail.assert_ok();
    let detail = detail.json();
    assert_eq!(detail["cc"], json!(["carol@example.com"]));
    assert_eq!(detail["bcc"], json!(["hidden@example.com"]));
    assert_eq!(detail["html"], Value::Null);
    assert!(
        detail["text"]
            .as_str()
            .unwrap()
            .contains("\n.a line that starts with a dot")
    );
    assert!(
        detail["headers"]
            .as_array()
            .unwrap()
            .contains(&json!({"name": "Subject", "value": "Your order"}))
    );

    let file = app.get(format!("/api/mails/{id}/attachments/0")).await;
    file.assert_ok()
        .assert_header("content-type", "text/csv")
        .assert_header("x-content-type-options", "nosniff")
        .assert_header_contains("content-disposition", "attachment; filename=\"items.csv\"");
    assert_eq!(file.text(), "id,name\n1,book\n");

    let raw = app.get(format!("/api/mails/{id}/raw")).await;
    raw.assert_ok().assert_header("content-type", "message/rfc822");
    assert_eq!(raw.text(), ORDER.replace("\r\n..", "\r\n."));

    app.get(format!("/api/mails/{id}/attachments/1"))
        .await
        .assert_not_found();
    app.get("/api/mails/not-an-id").await.assert_not_found();
    app.get("/api/mails/0193").await.assert_not_found();
}

#[laravel::test(app = with_mail_dir)]
async fn a_message_over_the_limit_is_refused_and_the_session_goes_on(app: Application) {
    let large = format!("Subject: Big\r\n\r\n{}\r\n", "x".repeat(40_000));
    let mut script = sending(&large, &["ann@example.com"]);
    script = script.replace("QUIT\r\n", "");
    script.push_str(&sending("Subject: Small\r\n\r\nHi\r\n", &["ann@example.com"]));

    let answers = converse(settings(1_000), &script).await;

    assert!(answers.contains("552 5.3.4 Message too large"), "{answers}");
    queued_id(&answers);
    app.get("/api/mails")
        .await
        .assert_ok()
        .assert_json(json!([{"subject": "Small"}]))
        .assert_json_count(1);
}

#[laravel::test(app = with_mail_dir)]
async fn auth_login_takes_any_name_and_password(_app: Application) {
    let answers = converse(
        settings(1_000),
        "EHLO app.test\r\nAUTH LOGIN\r\ndXNlcg==\r\ncGFzcw==\r\nNOOP\r\nRCPT TO:<a@example.com>\r\nQUIT\r\n",
    )
    .await;

    assert!(
        answers.contains("334 VXNlcm5hbWU6\r\n334 UGFzc3dvcmQ6\r\n235 2.7.0"),
        "{answers}"
    );
    assert!(
        answers.contains("250 2.0.0 Ok\r\n503 5.5.1 Send MAIL first"),
        "{answers}"
    );
}

#[laravel::test(app = with_mail_dir)]
async fn a_payload_mail_the_smtp_port_caught_is_not_stored_twice(app: Application) {
    let id = queued_id(&converse(settings(1_000_000), &sending(ORDER, &["ann@example.com"])).await);

    let payload = json!({"v": 2, "mails": [
        {"trace_id": "4bf92f3577b34da6a3ce929d0e0e4736", "from": "shop@example.com", "to": ["ann@example.com"],
         "subject": "Your order", "message_id": id, "sent_at": 1_734_700_000.6},
        {"trace_id": "t2", "from": "shop@example.com", "to": ["bob@example.com"],
         "subject": "Sent elsewhere", "message_id": "abc@mailer", "sent_at": 1_734_700_000.7}
    ]});
    buffer()
        .await
        .unwrap()
        .accept(Item {
            format: Format::Wiretap,
            body: payload.to_string().into_bytes(),
        })
        .await;
    app.tick("wiretap-drain").await.unwrap();

    app.get("/api/mails")
        .await
        .assert_ok()
        .assert_json_count(2)
        .assert_json(json!([{"id": id, "subject": "Your order"}, {"subject": "Sent elsewhere"}]));
}

#[laravel::test(app = with_mail_dir)]
async fn old_mail_goes_with_its_files(app: Application) {
    let id = queued_id(&converse(settings(1_000_000), &sending(ORDER, &["ann@example.com"])).await);
    let folder: PathBuf = app::mail::directory().join(&id);
    assert!(folder.join("message.eml").is_file());
    assert!(app::mail::stored_bytes().await > 0);

    app::mail::delete_before(Timestamp::now() + laravel::time::SignedDuration::from_secs(1))
        .await
        .unwrap();

    assert!(!folder.exists());
    app.get("/api/mails").await.assert_ok().assert_json_count(0);
}
