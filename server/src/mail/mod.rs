//! Mail catching: an SMTP port that takes every message and keeps it, never sending it on.
//!
//! A message becomes a row of `mails`; its raw form and its attachments stay as files in a
//! directory of its own under `WIRETAP_MAIL_PATH`, so the database holds no file contents.
//! Retention and `WIRETAP_MAX_SIZE` remove the files with their rows.

mod read;
mod smtp;
mod store;

pub use read::{Attachment, Caught, Envelope, TRACE_HEADER, read};
pub use smtp::{Settings, listen, session};
pub use store::{RAW_FILE, caught_ids, delete_before, directory, is_id, prune, save, stored_bytes};
