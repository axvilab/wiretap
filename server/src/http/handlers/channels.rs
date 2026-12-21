//! Channels: the bot token and the webhook URL are write-only. Answers show them masked, and an
//! update that leaves them out keeps them.

use laravel::http::{Created, NoContent};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{InvalidInput, Sometimes};
use serde::Serialize;

use crate::models::{Channel, ChannelKind};
use crate::monitor::notify;

pub const TEST_TEXT: &str = "Test notification from Wiretap";

/// What may be set on a channel. Every field may be left out of an update.
#[laravel::input(fills = Channel)]
#[validate(anyone)]
#[derive(navis::Fields)]
pub struct ChannelInput {
    #[validate(required, max_length(255))]
    pub name: Sometimes<String>,
    pub kind: Sometimes<ChannelKind>,
    /// A Telegram bot token, as BotFather gives it.
    #[validate(regex(r"\A[0-9]{3,20}:[A-Za-z0-9_-]{20,100}\z"))]
    pub token: Sometimes<Option<String>>,
    /// A chat id, or `@name` of a public channel.
    #[validate(regex(r"\A(-?[0-9]{1,20}|@[A-Za-z0-9_]{4,64})\z"))]
    pub chat_id: Sometimes<Option<String>>,
    #[validate(url("https"), max_length(2048))]
    pub webhook_url: Sometimes<Option<String>>,
}

/// A channel as the API shows it.
#[derive(Serialize)]
pub struct ChannelView {
    pub id: i64,
    pub name: String,
    pub kind: ChannelKind,
    /// The end of the bot token only.
    pub token: Option<String>,
    pub chat_id: Option<String>,
    /// The scheme and host of the webhook only.
    pub webhook_url: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl From<Channel> for ChannelView {
    fn from(channel: Channel) -> Self {
        Self {
            id: channel.id,
            name: channel.name,
            kind: channel.kind,
            token: channel.token.as_deref().map(mask_token),
            chat_id: channel.chat_id,
            webhook_url: channel.webhook_url.as_deref().map(mask_url),
            created_at: channel.created_at,
            updated_at: channel.updated_at,
        }
    }
}

pub async fn index() -> laravel::Result<Json<Vec<ChannelView>>> {
    let channels = Channel::query().order_by(Channel::name).get().await?;
    Ok(Json(channels.into_iter().map(ChannelView::from).collect()))
}

pub async fn show(channel: Channel) -> Json<ChannelView> {
    Json(channel.into())
}

pub async fn store(Valid(input): Valid<ChannelInput>) -> laravel::Result<Created<ChannelView>> {
    let (name, kind) = check_new(&input)?;

    let channel = create!(Channel { name, kind, ..input }).await?;
    Ok(Created(channel.into()))
}

pub async fn update(mut channel: Channel, Valid(input): Valid<ChannelInput>) -> laravel::Result<Json<ChannelView>> {
    check_change(&channel, &input)?;

    update!(channel { ..input }).await?;
    Ok(Json(channel.into()))
}

/// What a new channel needs besides the input's rules: a name, a kind, and what that kind sends
/// with. Gives the name and the kind.
pub fn check_new(input: &ChannelInput) -> laravel::Result<(String, ChannelKind)> {
    let mut errors = InvalidInput::new();
    if input.name.is_missing() {
        errors.add("name", "The name field is required.");
    }
    if input.kind.is_missing() {
        errors.add("kind", "The kind field is required.");
    }
    let (Some(name), Some(kind)) = (input.name.present().cloned(), input.kind.present().copied()) else {
        return Err(errors.into());
    };
    let given = |field: &Sometimes<Option<String>>| field.present().cloned().flatten();
    complete(
        kind,
        given(&input.token),
        given(&input.chat_id),
        given(&input.webhook_url),
    )?;
    Ok((name, kind))
}

/// The same for a change of `channel`: a secret the input leaves out stays as it is.
pub fn check_change(channel: &Channel, input: &ChannelInput) -> laravel::Result<()> {
    let kept = |field: &Sometimes<Option<String>>, current: &Option<String>| match field {
        Sometimes::Present(value) => value.clone(),
        Sometimes::Missing => current.clone(),
    };
    complete(
        input.kind.present().copied().unwrap_or(channel.kind),
        kept(&input.token, &channel.token),
        kept(&input.chat_id, &channel.chat_id),
        kept(&input.webhook_url, &channel.webhook_url),
    )
}

/// Deletes the channel with its alert rules.
pub async fn destroy(channel: Channel) -> laravel::Result<NoContent> {
    channel.delete().await?;
    Ok(NoContent)
}

/// Sends a test message; a failure answers `502` with the reason.
pub async fn test(channel: Channel) -> Response {
    match notify::send(&channel, TEST_TEXT).await {
        Ok(()) => Json(serde_json::json!({ "sent": true })).into_response(),
        Err(reason) => Json(serde_json::json!({ "message": reason })).with_status(StatusCode::BAD_GATEWAY),
    }
}

/// What each kind of channel needs.
pub fn complete(
    kind: ChannelKind,
    token: Option<String>,
    chat_id: Option<String>,
    webhook_url: Option<String>,
) -> laravel::Result<()> {
    let mut errors = InvalidInput::new();
    match kind {
        ChannelKind::Telegram => {
            if token.is_none() {
                errors.add("token", "A Telegram channel needs its token.");
            }
            if chat_id.is_none() {
                errors.add("chat_id", "A Telegram channel needs its chat id.");
            }
        }
        ChannelKind::Slack | ChannelKind::Teams => {
            if webhook_url.is_none() {
                errors.add("webhook_url", "A Slack or Teams channel needs a webhook URL.");
            }
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.into()) }
}

/// The last four characters, the rest hidden.
pub fn mask_token(token: &str) -> String {
    let tail: String = token
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("****{tail}")
}

/// The scheme and host, the secret path hidden.
pub fn mask_url(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(url) => format!("{}://{}/****", url.scheme(), url.host_str().unwrap_or_default()),
        Err(_) => "****".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_masked() {
        assert_eq!(mask_token("123456:ABCDEFGHIJKLMNOPQRSTwxyz"), "****wxyz");
        assert_eq!(
            mask_url("https://hooks.slack.com/services/T000/B000/XXXX"),
            "https://hooks.slack.com/****"
        );
    }
}
