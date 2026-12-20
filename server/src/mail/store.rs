//! Caught mail on disk and in `mails`: a directory per mail with `message.eml` and one file per
//! attachment, named by its position, and a row that lists them.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_duckdb as duck;

use super::{Envelope, read};
use crate::config::Wiretap;
use crate::telemetry::Mail;

/// The raw message in a mail's directory.
pub const RAW_FILE: &str = "message.eml";

#[derive(duck::FromRow)]
struct Id {
    id: String,
}

/// Where caught mail is kept: `WIRETAP_MAIL_PATH`, from the application's base path.
pub fn directory() -> PathBuf {
    let config = laravel::config();
    config.app.base_path.join(&config.section::<Wiretap>().mail_path)
}

/// Keeps a message: its files first, then its row. Returns the mail's id.
pub async fn save(directory: &Path, envelope: &Envelope, raw: Vec<u8>) -> laravel::Result<String> {
    let id = Mail::new_id();
    let caught = read(id.clone(), envelope, &raw, Timestamp::now());
    let folder = directory.join(&id);

    let written = write_files(&folder, &raw, &caught.files).await;
    let stored = match written {
        Ok(()) => append(&caught.mail).await.map_err(laravel::Error::from),
        Err(error) => Err(error.into()),
    };
    if let Err(error) = stored {
        remove(&folder).await;
        return Err(error);
    }
    Ok(id)
}

async fn write_files(folder: &Path, raw: &[u8], files: &[Vec<u8>]) -> std::io::Result<()> {
    tokio::fs::create_dir_all(folder).await?;
    tokio::fs::write(folder.join(RAW_FILE), raw).await?;
    for (n, bytes) in files.iter().enumerate() {
        tokio::fs::write(folder.join(n.to_string()), bytes).await?;
    }
    Ok(())
}

async fn append(mail: &Mail) -> duck::Result<()> {
    duck::append("mails", [mail]).await?;
    duck::flush().await
}

async fn remove(folder: &Path) {
    if let Err(error) = tokio::fs::remove_dir_all(folder).await
        && error.kind() != ErrorKind::NotFound
    {
        tracing::warn!(%error, folder = %folder.display(), "a caught mail's files can't be removed");
    }
}

/// Of these ids, those of mails already stored. A mail from a payload whose mailer reported one
/// of them went through the SMTP port, which keeps it in full.
pub async fn caught_ids(ids: Vec<String>) -> duck::Result<Vec<String>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let found = duck::query!("SELECT id FROM mails WHERE id IN ({...ids})")
        .select_as::<Id>()
        .await?;
    Ok(found.into_iter().map(|row| row.id).collect())
}

/// Deletes the mails sent before `cutoff`, with their files.
pub async fn delete_before(cutoff: Timestamp) -> duck::Result<()> {
    let old = duck::query!("SELECT id FROM mails WHERE sent_at < {cutoff}")
        .select_as::<Id>()
        .await?;
    let directory = directory();
    for row in old {
        if is_id(&row.id) {
            remove(&directory.join(&row.id)).await;
        }
    }
    duck::query!("DELETE FROM mails WHERE sent_at < {cutoff}")
        .execute()
        .await?;
    Ok(())
}

/// The tick: deletes mail older than `WIRETAP_RETENTION_DAYS`.
pub async fn prune() -> laravel::Result<()> {
    let days = laravel::config().section::<Wiretap>().retention_days;
    if days == 0 {
        return Ok(());
    }
    delete_before(Timestamp::now() - i64::from(days).days()).await?;
    Ok(())
}

/// The bytes the files of caught mail take.
pub async fn stored_bytes() -> u64 {
    let mut total = 0;
    let Ok(mut folders) = tokio::fs::read_dir(directory()).await else {
        return 0;
    };
    while let Ok(Some(folder)) = folders.next_entry().await {
        let Ok(mut files) = tokio::fs::read_dir(folder.path()).await else {
            continue;
        };
        while let Ok(Some(file)) = files.next_entry().await {
            if let Ok(metadata) = file.metadata().await {
                total += metadata.len();
            }
        }
    }
    total
}

/// Whether a mail id is safe as a directory name: the hex digits and dashes of a UUID.
pub fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}
