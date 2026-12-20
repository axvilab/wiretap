use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// Where a channel sends its messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    Telegram,
    Slack,
    Teams,
}

/// A place alerts go: a Telegram chat, or a Slack or Teams incoming webhook.
///
/// The bot token and the webhook URL are secrets: they never leave as they are, see
/// [`crate::http::handlers::channels`].
#[model]
pub struct Channel {
    pub id: i64,
    pub name: String,
    pub kind: ChannelKind,
    /// The Telegram bot token.
    #[serde(skip)]
    pub token: Option<String>,
    /// The Telegram chat: its id, or `@name` of a public channel.
    pub chat_id: Option<String>,
    /// The Slack or Teams incoming webhook.
    #[serde(skip)]
    pub webhook_url: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
