//! Channels in the panel: the bot token and the webhook URL are written, never shown back. The
//! table and the channel's page show them masked, as the API does, and the edit form leaves them
//! empty: a field left empty keeps what is saved.

use laravel::model::{CreateBuilder, UpdateBuilder};
use laravel::validation::Sometimes;
use navis::block::{Block, CodeLanguage, Detail, Text};
use navis::kind::PasswordKind;
use navis::{
    Action, Actions, Color, Direction, Done, Form, Icon, MenuGroup, Notice, PageContext, RecordContext, RecordView,
    Resource, Screens, Table,
};

use super::WATCHING;
use crate::http::handlers::channels::{self, ChannelInput, TEST_TEXT, mask_token, mask_url};
use crate::models::{Channel, ChannelKind, User};
use crate::monitor::notify;

const KEEP: &str = "Saved webhooks aren't shown: leave it empty to keep the one saved.";

pub struct Channels;

#[navis::resource(input = ChannelInput)]
impl Resource for Channels {
    type Model = Channel;
    const ICON: Icon = Icon::Megaphone;
    const GROUP: Option<MenuGroup> = Some(WATCHING);
    const SORT: i32 = 1;

    fn table(table: Table<Channel>) -> Table<Channel> {
        table
            .column(Channel::name)
            .searchable()
            .sortable()
            .column(Channel::kind)
            .badge()
            .computed("sends_to", |channel: &Channel| sends_to(channel))
            .label("Sends to")
            .code(CodeLanguage::Text)
            .default_sort(Channel::name, Direction::Ascending)
    }

    fn form(form: Form<Channel>) -> Form<Channel> {
        form.field(Channel::name)
            .field(Channel::kind)
            .field(Channel::token)
            .kind(PasswordKind)
            .helper("The bot's token from BotFather. Saved tokens aren't shown: leave it empty to keep the one saved.")
            .visible_when(Channel::kind, ChannelKind::Telegram)
            .field(Channel::chat_id)
            .label("Chat id")
            .helper("The chat's id, or @name of a public channel.")
            .visible_when(Channel::kind, ChannelKind::Telegram)
            .field(Channel::webhook_url)
            .label("Webhook URL")
            .kind(PasswordKind)
            .helper(KEEP)
            .visible_when(Channel::kind, ChannelKind::Slack)
            .visible_when(Channel::kind, ChannelKind::Teams)
    }

    fn view(view: RecordView<Channel>) -> RecordView<Channel> {
        view.detail(Channel::name)
            .detail(Channel::kind)
            .badge()
            .detail(Channel::chat_id)
            .label("Chat id")
    }

    async fn store(
        _cx: PageContext<User>,
        input: &ChannelInput,
        create: CreateBuilder<Channel>,
    ) -> navis::Result<Channel> {
        channels::check_new(input)?;
        create.await
    }

    /// A secret's box left empty keeps the secret saved: the panel never fills it in.
    async fn update(
        cx: RecordContext<User, Channel>,
        input: &ChannelInput,
        update: UpdateBuilder<'_, Channel>,
    ) -> navis::Result<()> {
        // The record the panel hands over has its secrets left out, as everywhere it shows.
        let Some(saved) = Channel::find(cx.record().id).await? else {
            return Err(laravel::abort(404));
        };
        let token = given_or(&input.token, &saved.token);
        let webhook_url = given_or(&input.webhook_url, &saved.webhook_url);
        let chat_id = match &input.chat_id {
            Sometimes::Present(chat_id) => chat_id.clone(),
            Sometimes::Missing => saved.chat_id.clone(),
        };
        let kind = input.kind.present().copied().unwrap_or(saved.kind);
        channels::complete(kind, token.clone(), chat_id, webhook_url.clone())?;
        update
            .set(Channel::token, token)
            .set(Channel::webhook_url, webhook_url)
            .await
    }

    fn actions(actions: Actions<Channel>) -> Actions<Channel> {
        actions.row(
            Action::new("send-test")
                .label("Send a test")
                .icon(Icon::Send)
                .on_record()
                .run(async |cx: RecordContext<User, Channel>| {
                    Ok(match notify::send(cx.record(), TEST_TEXT).await {
                        Ok(()) => Done::notice("Test sent"),
                        Err(reason) => {
                            Done::notice(Notice::new("The test wasn't sent").body(reason).color(Color::Danger))
                        }
                    })
                }),
        )
    }

    /// The secret, masked, beside the channel's values.
    fn screens(screens: Screens<Channel>) -> Screens<Channel> {
        screens.record(|record| record.aside_using(async |cx: RecordContext<User, Channel>| Ok(secret(cx.record()))))
    }
}

/// What was typed, or what is saved when nothing was.
fn given_or(field: &Sometimes<Option<String>>, saved: &Option<String>) -> Option<String> {
    match field {
        Sometimes::Present(Some(value)) => Some(value.clone()),
        Sometimes::Present(None) | Sometimes::Missing => saved.clone(),
    }
}

/// Where the channel sends: the chat, or the webhook's host; never the secret.
fn sends_to(channel: &Channel) -> String {
    match channel.kind {
        ChannelKind::Telegram => channel.chat_id.clone().unwrap_or_default(),
        ChannelKind::Slack | ChannelKind::Teams => channel.webhook_url.as_deref().map(mask_url).unwrap_or_default(),
    }
}

fn secret(channel: &Channel) -> Vec<Block> {
    let shown = match channel.kind {
        ChannelKind::Telegram => ("Token", channel.token.as_deref().map(mask_token)),
        ChannelKind::Slack | ChannelKind::Teams => ("Webhook URL", channel.webhook_url.as_deref().map(mask_url)),
    };
    let (label, value) = shown;
    vec![
        Detail::new(label, Text::new(value.unwrap_or_default()).mono())
            .helper("Only its end, or its host, is shown.")
            .into(),
    ]
}
