//! The web interface: a Navis panel at the root of the web port, beside the read API under `/api`.
//! The addresses of the panel at `/admin`, as it was before, lead to the same pages.

pub mod alerts;
pub mod channels;
pub mod checks;
pub mod commands;
pub mod exceptions;
pub mod home;
pub mod jobs;
pub mod logs;
pub mod mails;
pub mod performance;
pub mod period;
pub mod queries;
pub mod requests;
pub mod sign_in;
pub mod sites;
pub mod trace;

use laravel::crypt::{Cipher, Encrypter};
use navis::csp::{Csp, Source};
use navis::theme::Theme;
use navis::{Icon, MenuGroup, NewUser, Panel};

use crate::models::User;

/// What the apps did: requests, jobs, commands and their log.
pub const ACTIVITY: MenuGroup = MenuGroup::new("Activity").icon(Icon::Activity).sort(0);

/// Sites, where their alerts go, and which ones they send.
pub const WATCHING: MenuGroup = MenuGroup::new("Watching").icon(Icon::Radar).sort(1);

/// Wiretap's mark: an ear on a violet square.
const MARK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 34 34" aria-hidden="true"><rect width="34" height="34" rx="9" fill="#8b3fe0"/><ellipse cx="19" cy="19" rx="9" ry="5" fill="#f3e8ff"/><rect x="17" y="10" width="5" height="5" rx="1.5" fill="#f3e8ff"/><path d="M8 15c-1.6 2.4-1.6 5.6 0 8M5.5 13c-2.6 3.6-2.6 8.4 0 12" stroke="#f3e8ff" stroke-width="1.6" fill="none" stroke-linecap="round"/></svg>"##;

pub fn panel() -> Panel<User> {
    Panel::<User>::new()
        .path("/")
        .brand("Wiretap")
        .mark(MARK)
        .theme(Theme::new().primary("#7c3aed"))
        // A mail's pictures from other sites, only once its reader asks for them.
        .content_security_policy(Csp::new().img(Source::Https))
        .login_note(format!(
            "Sign in as {} with the password of WIRETAP_PASSWORD.",
            sign_in::EMAIL
        ))
        .make_user(async |new: NewUser| {
            laravel::model::create!(User {
                name: new.name,
                email: new.email,
                password: new.password,
            })
            .await
        })
}

/// The key in the file at `path`, or a new one written there.
pub fn key(path: &str) -> String {
    if let Ok(key) = std::fs::read_to_string(path)
        && !key.trim().is_empty()
    {
        return key.trim().to_owned();
    }
    let key = Encrypter::generate_key(Cipher::Aes256Cbc);
    if let Err(error) = write_private(path, &key) {
        tracing::warn!(path, %error, "the session key can't be kept; set APP_KEY, or sign-ins end with each restart");
    }
    key
}

fn write_private(path: &str, key: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    if let Some(parent) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(key.as_bytes())
}
