//! Caught mail: the list, newest first, and one mail with its headers, its HTML drawn in a
//! sandbox, its text and its files.

use laravel::time::Timestamp;
use laravel_duckdb as duck;
use navis::block::{Badge, Block, Button, Code, DataTable, Detail, EmptyState, Grid, HtmlPreview, Row, Section, Text};
use navis::{
    CanSearch, CanSort, Color, Columns, Direction, Height, Icon, Look, Page, PageContext, PageSize, Rows, Table,
    TableAsk, TableData,
};
use serde_json::Value;

use crate::mail::{self, Attachment};
use crate::models::User;
use crate::telemetry::Mail;

/// A mail in the list.
#[derive(Clone, Debug, navis::TableRow)]
pub struct MailRow {
    #[table_row(key)]
    pub id: String,
    pub subject: String,
    pub from: String,
    pub to: String,
    pub files: i64,
    pub sent_at: Timestamp,
}

#[derive(duck::FromRow)]
struct Listed {
    id: String,
    subject: String,
    from: String,
    to: Value,
    attachments: Value,
    sent_at: Timestamp,
}

#[derive(Default)]
pub struct Mails;

#[navis::table_data]
impl TableData for Mails {
    type Row = MailRow;
    type Narrow = ();

    fn table(table: Table<Mails>) -> Table<Mails> {
        table
            .column(MailRow::subject)
            .searchable()
            .column(MailRow::to)
            .searchable()
            .column(MailRow::from)
            .visible_from(navis::Screen::Laptop)
            .column(MailRow::files)
            .label("Attachments")
            .visible_from(navis::Screen::Tablet)
            .column(MailRow::sent_at)
            .label("Sent")
            .since()
            .sortable()
            .row_link(|row: &MailRow| Some(url_for(&row.id)))
            .default_sort(MailRow::sent_at, Direction::Descending)
            .page_sizes([PageSize::Rows(25), PageSize::Rows(100)])
            .per_page(PageSize::Rows(25))
    }

    async fn rows(&self, ask: TableAsk<'_, Self>) -> navis::Result<Rows<MailRow>> {
        let search = ask.search().unwrap_or_default().to_lowercase();
        let oldest_first = matches!(ask.sort(), Some((_, Direction::Ascending)));
        let (limit, offset) = (ask.limit(), ask.offset());
        let listed = duck::query!(
            r#"SELECT id, subject, "from", "to", attachments, sent_at FROM mails
               WHERE {search} = '' OR contains(lower(subject), {search}) OR contains(lower(CAST("to" AS VARCHAR)), {search})
               ORDER BY CASE WHEN {oldest_first} THEN epoch_us(sent_at) ELSE -epoch_us(sent_at) END
               LIMIT {limit} OFFSET {offset}"#
        )
        .select_as::<Listed>()
        .await?;
        let total = duck::query!(
            r#"SELECT count(*) FROM mails
               WHERE {search} = '' OR contains(lower(subject), {search}) OR contains(lower(CAST("to" AS VARCHAR)), {search})"#
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);

        let rows = listed
            .into_iter()
            .map(|mail| MailRow {
                id: mail.id,
                subject: mail.subject,
                from: mail.from,
                to: addresses(&mail.to),
                files: mail.attachments.as_array().map_or(0, |files| files.len() as i64),
                sent_at: mail.sent_at,
            })
            .collect();
        Ok(Rows::counted(rows, u64::try_from(total).unwrap_or(0)))
    }
}

impl CanSearch for Mails {}
impl CanSort for Mails {}

/// The list of caught mail, or one mail when the address names it.
#[navis::page(icon = Icon::Mail, label = "Mail", sort = 1)]
pub async fn mails(cx: PageContext<User>) -> navis::Result<Page> {
    let Some(id) = cx.query("id").map(str::to_owned) else {
        return Ok(Page::new("Mail")
            .description("Every mail the apps sent to the SMTP port, newest first")
            .add(DataTable::<Mails>::new()));
    };
    let found = if mail::is_id(&id) {
        duck::query!("SELECT * FROM mails WHERE id = {id}")
            .select_one_as::<Mail>()
            .await?
    } else {
        None
    };
    let Some(mail) = found else {
        return Ok(Page::new("Mail").add(
            EmptyState::new("No mail has this id")
                .description("It may be older than the data Wiretap keeps.")
                .icon(Icon::MailX)
                .actions([Button::link("All mail", navis::url::page::<mails>())]),
        ));
    };
    let images = cx.query("images") == Some("1");
    Ok(one(&cx, &mail, images))
}

/// The address of a mail's page.
pub fn url_for(id: &str) -> String {
    let id: String = url::form_urlencoded::byte_serialize(id.as_bytes()).collect();
    format!("{}?id={id}", navis::url::page::<mails>())
}

fn one(cx: &PageContext<User>, mail: &Mail, images: bool) -> Page {
    let attachments: Vec<Attachment> = serde_json::from_value(mail.attachments.clone()).unwrap_or_default();
    let subject = if mail.subject.is_empty() {
        cx.text("(no subject)")
    } else {
        mail.subject.clone()
    };

    let mut headers = Grid::new(Columns::Two)
        .add(Detail::new("From", Text::new(mail.from.clone())))
        .add(Detail::new("To", Text::new(addresses(&mail.to))))
        .add(Detail::new("Sent", Text::new(cx.date_time(mail.sent_at))));
    for (label, list) in [("Cc", &mail.cc), ("Bcc", &mail.bcc)] {
        let shown = addresses(list);
        if !shown.is_empty() {
            headers = headers.add(Detail::new(label, Text::new(shown)));
        }
    }
    if let Some(trace_id) = &mail.trace_id {
        headers = headers.add(
            Detail::new("Sent by", Text::new(trace_id.clone()).mono()).link(super::trace::url_for(trace_id, None)),
        );
    }

    let raw = format!("/mail-files/{}/raw", mail.id);
    let mut page = Page::new(subject)
        .actions([
            Button::link("All mail", navis::url::page::<mails>())
                .look(Look::Outline)
                .icon(Icon::ArrowLeft),
            Button::link("Download .eml", raw)
                .look(Look::Outline)
                .icon(Icon::Download),
        ])
        .add(headers);

    if let Some(html) = mail.html.clone().filter(|html| !html.trim().is_empty()) {
        let switch = if images {
            Button::link("Hide pictures", url_for(&mail.id)).look(Look::Outline)
        } else {
            Button::link("Show pictures", format!("{}&images=1", url_for(&mail.id)))
                .look(Look::Outline)
                .tooltip("Pictures from other sites tell them the mail was opened")
        };
        let preview = HtmlPreview::new(html).height(Height::Large);
        page = page.add(Section::new("HTML").actions([switch.icon(Icon::Image)]).add(if images {
            preview.load_images()
        } else {
            preview
        }));
    }
    if let Some(text) = mail.text.clone().filter(|text| !text.trim().is_empty()) {
        page = page.add(Section::new("Text").add(Code::new(text).copyable()));
    }
    if !attachments.is_empty() {
        page = page.add(Section::new("Attachments").add(files(&mail.id, &attachments)));
    }
    page.add(all_headers(&mail.headers))
}

fn files(id: &str, attachments: &[Attachment]) -> Row {
    attachments.iter().enumerate().fold(Row::new(), |row, (n, attachment)| {
        row.add(
            Button::link(
                format!("{} ({})", attachment.name, size(attachment.size)),
                format!("/mail-files/{id}/attachments/{n}"),
            )
            .look(Look::Outline)
            .icon(Icon::Paperclip),
        )
    })
}

/// Every header as it came, folded.
fn all_headers(headers: &Value) -> Block {
    let lines: Vec<String> = headers
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|header| {
            Some(format!(
                "{}: {}",
                header.get("name")?.as_str()?,
                header.get("value")?.as_str()?
            ))
        })
        .collect();
    if lines.is_empty() {
        return Badge::new("No headers: the app reported this mail itself")
            .color(Color::Neutral)
            .into();
    }
    Section::new("Headers")
        .collapsed()
        .add(Code::new(lines.join("\n")).copyable())
        .into()
}

/// A JSON list of addresses as one line.
fn addresses(list: &Value) -> String {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

fn size(bytes: u64) -> String {
    #[expect(clippy::cast_precision_loss, reason = "a size to one decimal")]
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}
