//! A raw message turned into a `mails` row and the bytes of its attachments.

use laravel::time::Timestamp;
use mail_parser::{AddressList, Header, HeaderValue, MessageParser, MessagePart, PartKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::telemetry::Mail;

/// The header that links a mail to the trace that sent it; the PHP package adds it.
pub const TRACE_HEADER: &str = "X-Wiretap-Trace";

/// Who sent the message to whom, as the SMTP commands said.
#[derive(Clone, Debug, Default)]
pub struct Envelope {
    pub from: String,
    pub to: Vec<String>,
}

/// One attachment, as the `attachments` column lists it. Its bytes are the file named by its
/// position in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub content_type: String,
    pub size: u64,
    /// Shown inside the message, such as an image of the HTML body.
    #[serde(default)]
    pub inline: bool,
    /// The id the HTML body refers to it by, as `cid:<id>`.
    #[serde(default)]
    pub content_id: Option<String>,
}

/// A caught message: its row, and the bytes of each attachment in the order the row lists them.
#[derive(Debug)]
pub struct Caught {
    pub mail: Mail,
    pub files: Vec<Vec<u8>>,
}

/// Reads a raw message. Recipients of the envelope that no header names are its Bcc.
pub fn read(id: String, envelope: &Envelope, raw: &[u8], received_at: Timestamp) -> Caught {
    let mut mail = Mail {
        id,
        trace_id: None,
        from: envelope.from.clone(),
        to: json!([]),
        cc: json!([]),
        bcc: json!([]),
        subject: String::new(),
        html: None,
        text: None,
        headers: json!([]),
        attachments: json!([]),
        size: i64::try_from(raw.len()).ok(),
        message_id: None,
        sent_at: received_at,
    };
    let Some(message) = MessageParser::default().parse(raw) else {
        mail.bcc = json!(envelope.to);
        mail.text = Some(String::from_utf8_lossy(raw).into_owned());
        return Caught {
            mail,
            files: Vec::new(),
        };
    };

    let to = addresses(message.to());
    let cc = addresses(message.cc());
    let mut bcc = addresses(message.bcc());
    for recipient in &envelope.to {
        let named = |list: &[String]| list.iter().any(|address| address.eq_ignore_ascii_case(recipient));
        if !named(&to) && !named(&cc) && !named(&bcc) {
            bcc.push(recipient.clone());
        }
    }

    if let Some(from) = addresses(message.from()).into_iter().next() {
        mail.from = from;
    }
    mail.to = json!(to);
    mail.cc = json!(cc);
    mail.bcc = json!(bcc);
    mail.subject = message.subject().unwrap_or_default().to_owned();
    mail.message_id = message.message_id().map(str::to_owned);
    mail.text = joined(message.text_body().filter(|part| matches!(part.kind(), PartKind::Text)));
    mail.html = joined(message.html_body().filter(|part| matches!(part.kind(), PartKind::Html)));
    mail.headers = Value::Array(
        message
            .headers()
            .iter()
            .map(|header| json!({"name": header.raw_name(), "value": header_text(&header)}))
            .collect(),
    );
    mail.trace_id = message
        .headers()
        .get(TRACE_HEADER)
        .map(|header| header_text(&header))
        .filter(|trace_id| is_trace_id(trace_id));

    let mut attachments = Vec::new();
    let mut files = Vec::new();
    let parts = message.root().parts().filter(is_file);
    for (n, part) in parts.enumerate() {
        let bytes = part.decoded().into_owned();
        attachments.push(Attachment {
            name: part
                .attachment_name()
                .map_or_else(|| format!("attachment-{}", n + 1), str::to_owned),
            content_type: content_type(&part),
            size: bytes.len() as u64,
            inline: part.is_inline(),
            content_id: part.content_id().map(str::to_owned),
        });
        files.push(bytes);
    }
    mail.attachments = json!(attachments);

    Caught { mail, files }
}

fn addresses(list: Option<AddressList<'_>>) -> Vec<String> {
    list.map(|list| {
        list.mailboxes()
            .filter_map(|mailbox| mailbox.address())
            .map(str::to_owned)
            .collect()
    })
    .unwrap_or_default()
}

/// The text of the parts, decoded from their charsets; `None` when there are none.
fn joined<'m>(parts: impl Iterator<Item = MessagePart<'m>>) -> Option<String> {
    let texts: Vec<String> = parts
        .filter_map(|part| part.text())
        .map(std::borrow::Cow::into_owned)
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

/// A part kept as a file: anything that isn't a multipart or a text of the body.
fn is_file(part: &MessagePart<'_>) -> bool {
    if part.is_multipart() {
        return false;
    }
    !(part.is_text() && (part.in_text_body() || part.in_html_body()))
}

fn content_type(part: &MessagePart<'_>) -> String {
    if part.is_message() {
        return "message/rfc822".to_owned();
    }
    match part.content_type() {
        Some(kind) => match kind.subtype() {
            Some(subtype) => format!("{}/{subtype}", kind.ctype()).to_ascii_lowercase(),
            None => kind.ctype().to_ascii_lowercase(),
        },
        None => "application/octet-stream".to_owned(),
    }
}

/// A header's decoded text when it has one, otherwise its raw value on one line.
fn header_text(header: &Header<'_>) -> String {
    if let HeaderValue::Text(text) = header.value() {
        return text.to_owned();
    }
    String::from_utf8_lossy(header.raw_value())
        .split(['\r', '\n'])
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A W3C trace id or the id of a format v1 trace: letters, digits, `-`, `_` and `.`.
fn is_trace_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn envelope(to: &[&str]) -> Envelope {
        Envelope {
            from: "bounce@example.com".into(),
            to: to.iter().map(|address| (*address).to_owned()).collect(),
        }
    }

    fn caught(to: &[&str], raw: &str) -> Caught {
        read("m1".into(), &envelope(to), raw.as_bytes(), Timestamp::UNIX_EPOCH)
    }

    fn attachments(caught: &Caught) -> Vec<Attachment> {
        serde_json::from_value(caught.mail.attachments.clone()).unwrap()
    }

    #[test]
    fn a_multipart_mail_keeps_text_html_and_attachment() {
        let raw = concat!(
            "From: Shop <shop@example.com>\r\n",
            "To: Ann <ann@example.com>, bob@example.com\r\n",
            "Cc: carol@example.com\r\n",
            "Subject: Your order\r\n",
            "Message-ID: <order-1@example.com>\r\n",
            "X-Wiretap-Trace: 4bf92f3577b34da6a3ce929d0e0e4736\r\n",
            "Content-Type: multipart/mixed; boundary=\"mixed\"\r\n",
            "\r\n",
            "--mixed\r\n",
            "Content-Type: multipart/alternative; boundary=\"alt\"\r\n",
            "\r\n",
            "--alt\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "\r\n",
            "Thanks for the order.\r\n",
            "--alt\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "\r\n",
            "<p>Thanks for the order.</p>\r\n",
            "--alt--\r\n",
            "--mixed\r\n",
            "Content-Type: application/pdf; name=\"invoice.pdf\"\r\n",
            "Content-Disposition: attachment; filename=\"invoice.pdf\"\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "\r\n",
            "JVBERi0xLjQK\r\n",
            "--mixed--\r\n",
        );

        let caught = caught(&["ann@example.com", "bob@example.com", "carol@example.com"], raw);
        let mail = &caught.mail;

        assert_eq!(mail.from, "shop@example.com");
        assert_eq!(mail.to, json!(["ann@example.com", "bob@example.com"]));
        assert_eq!(mail.cc, json!(["carol@example.com"]));
        assert_eq!(mail.bcc, json!([]));
        assert_eq!(mail.subject, "Your order");
        assert_eq!(mail.message_id.as_deref(), Some("order-1@example.com"));
        assert_eq!(mail.trace_id.as_deref(), Some("4bf92f3577b34da6a3ce929d0e0e4736"));
        assert_eq!(mail.text.as_deref().map(str::trim), Some("Thanks for the order."));
        assert_eq!(
            mail.html.as_deref().map(str::trim),
            Some("<p>Thanks for the order.</p>")
        );
        assert_eq!(mail.size, Some(raw.len() as i64));
        assert!(
            mail.headers
                .as_array()
                .unwrap()
                .contains(&json!({"name": "Subject", "value": "Your order"}))
        );

        assert_eq!(
            attachments(&caught),
            [Attachment {
                name: "invoice.pdf".into(),
                content_type: "application/pdf".into(),
                size: 9,
                inline: false,
                content_id: None,
            }]
        );
        assert_eq!(caught.files, [b"%PDF-1.4\n".to_vec()]);
    }

    #[test]
    fn an_inline_image_is_a_file_the_html_refers_to() {
        let raw = concat!(
            "From: a@example.com\r\n",
            "To: b@example.com\r\n",
            "Subject: Logo\r\n",
            "Content-Type: multipart/related; boundary=\"rel\"\r\n",
            "\r\n",
            "--rel\r\n",
            "Content-Type: text/html\r\n",
            "\r\n",
            "<img src=\"cid:logo@example.com\">\r\n",
            "--rel\r\n",
            "Content-Type: image/png\r\n",
            "Content-ID: <logo@example.com>\r\n",
            "Content-Disposition: inline; filename=\"logo.png\"\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "\r\n",
            "iVBORw0KGgo=\r\n",
            "--rel--\r\n",
        );

        let caught = caught(&["b@example.com"], raw);

        assert_eq!(
            caught.mail.html.as_deref().map(str::trim),
            Some("<img src=\"cid:logo@example.com\">")
        );
        assert_eq!(caught.mail.text, None);
        let attachments = attachments(&caught);
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].name, "logo.png");
        assert_eq!(attachments[0].content_type, "image/png");
        assert!(attachments[0].inline);
        assert_eq!(attachments[0].content_id.as_deref(), Some("logo@example.com"));
        assert_eq!(caught.files[0], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn envelope_recipients_no_header_names_are_bcc() {
        let raw = "From: a@example.com\r\nTo: b@example.com\r\nSubject: Hi\r\n\r\nHello\r\n";

        let caught = caught(&["B@example.com", "secret@example.com"], raw);

        assert_eq!(caught.mail.to, json!(["b@example.com"]));
        assert_eq!(caught.mail.bcc, json!(["secret@example.com"]));
        assert!(caught.files.is_empty());
        assert_eq!(caught.mail.attachments, json!([]));
    }

    #[test]
    fn other_charsets_are_decoded_to_utf8() {
        let raw = concat!(
            "From: a@example.com\r\n",
            "To: b@example.com\r\n",
            "Subject: =?windows-1251?B?z/Do4uXy?=\r\n",
            "Content-Type: text/plain; charset=iso-8859-1\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n",
            "\r\n",
            "Caf=E9 cr=E8me\r\n",
        );

        let caught = caught(&["b@example.com"], raw);

        assert_eq!(caught.mail.subject, "Привет");
        assert_eq!(caught.mail.text.as_deref().map(str::trim), Some("Café crème"));
    }

    #[test]
    fn a_trace_header_that_isnt_an_id_is_ignored() {
        let raw = "From: a@example.com\r\nX-Wiretap-Trace: <script>\r\n\r\nHi\r\n";

        assert_eq!(caught(&["b@example.com"], raw).mail.trace_id, None);
    }

    #[test]
    fn a_message_without_a_from_header_keeps_the_envelope_sender() {
        let raw = "Subject: Bare\r\n\r\nHi\r\n";

        let caught = caught(&["b@example.com"], raw);

        assert_eq!(caught.mail.from, "bounce@example.com");
        assert_eq!(caught.mail.bcc, json!(["b@example.com"]));
    }
}
