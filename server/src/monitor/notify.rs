//! Sending a message to the channels that asked to hear about a site's check.
//!
//! Each request redacts its URL, so the bot token and the webhook's secret path stay out of logs,
//! traces and errors.

use laravel::http::client::{self, Backoff};
use laravel::time::ToSpan;
use serde_json::json;

use crate::models::{Alert, Channel, ChannelKind, Site};
use crate::telemetry::CheckKind;

pub const TELEGRAM_URL: &str = "https://api.telegram.org";

/// Sends `text` to every channel an alert rule ties to this site and check; a channel that
/// fails is logged, and the others still get it.
pub async fn alert(site: &Site, kind: CheckKind, text: &str) -> laravel::Result<()> {
    let mut ids = Alert::query()
        .filter(Alert::site_id.is_null() | Alert::site_id.eq(site.id))
        .filter(Alert::kind.is_null() | Alert::kind.eq(kind))
        .pluck(Alert::channel_id)
        .await?;
    ids.sort_unstable();
    ids.dedup();
    for channel in Channel::find_many(ids).await? {
        if let Err(error) = send(&channel, text).await {
            tracing::warn!(channel = channel.id, kind = ?channel.kind, %error, "an alert can't be sent");
        }
    }
    Ok(())
}

/// Sends `text` to one channel.
pub async fn send(channel: &Channel, text: &str) -> Result<(), String> {
    let missing = || "the channel is missing its token, chat or webhook".to_owned();
    let request = match channel.kind {
        ChannelKind::Telegram => {
            let (Some(token), Some(chat_id)) = (&channel.token, &channel.chat_id) else {
                return Err(missing());
            };
            client::post(format!("{TELEGRAM_URL}/bot{token}/sendMessage")).json(json!({
                "chat_id": chat_id,
                "text": text,
                "disable_web_page_preview": true,
            }))
        }
        ChannelKind::Slack => {
            let webhook = channel.webhook_url.as_deref().ok_or_else(missing)?;
            client::post(webhook).json(json!({ "text": slack_escape(text) }))
        }
        ChannelKind::Teams => {
            let webhook = channel.webhook_url.as_deref().ok_or_else(missing)?;
            client::post(webhook).json(teams_card(text))
        }
    };

    request
        .redact_url()
        .timeout(10.seconds())
        .retry(3, Backoff::exponential(500.milliseconds()))
        .retry_when(|error, _| {
            // A refused token or a deleted webhook doesn't get better by asking again.
            !error
                .response()
                .is_some_and(|response| response.client_error() && !matches!(response.status().as_u16(), 408 | 429))
        })
        .await
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Slack reads `&`, `<` and `>` as markup.
fn slack_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The Adaptive Card a Teams workflow webhook takes: the first line as the title.
fn teams_card(text: &str) -> serde_json::Value {
    let (title, rest) = text.split_once('\n').unwrap_or((text, ""));
    let mut body = vec![json!({ "type": "TextBlock", "text": title, "weight": "Bolder", "wrap": true })];
    if !rest.is_empty() {
        body.push(json!({ "type": "TextBlock", "text": rest, "wrap": true }));
    }
    json!({
        "type": "message",
        "attachments": [{
            "contentType": "application/vnd.microsoft.card.adaptive",
            "content": {
                "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
                "type": "AdaptiveCard",
                "version": "1.4",
                "body": body,
            },
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slack_text_cannot_mention_or_link() {
        assert_eq!(slack_escape("<!channel> & <a|b>"), "&lt;!channel&gt; &amp; &lt;a|b&gt;");
    }

    #[test]
    fn a_teams_card_takes_its_title_from_the_first_line() {
        let card = teams_card("Shop is down\n503 Service Unavailable");
        let body = &card["attachments"][0]["content"]["body"];
        assert_eq!(body[0]["text"], "Shop is down");
        assert_eq!(body[1]["text"], "503 Service Unavailable");
    }
}
