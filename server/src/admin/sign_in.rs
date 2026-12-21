//! Who signs in: the user `admin@wiretap.local`, whose password is `WIRETAP_PASSWORD`. Without
//! that variable the first start makes a password up and writes it to the log once. More users
//! come from `wiretap navis:user`.

use laravel::hash;
use laravel::model::create;

use crate::config::Wiretap;
use crate::models::User;

/// The email of the user `WIRETAP_PASSWORD` signs in.
pub const EMAIL: &str = "admin@wiretap.local";

/// Makes the admin user, or gives it the password of `WIRETAP_PASSWORD` when that changed. A
/// password that stays the same keeps its hash, so a restart signs no one out.
pub async fn prepare() -> laravel::Result<()> {
    let password = laravel::config()
        .section::<Wiretap>()
        .password
        .clone()
        .filter(|password| !password.is_empty());
    let admin = User::query().filter(User::email.eq(EMAIL)).first().await?;

    match (admin, password) {
        (Some(admin), Some(password)) => {
            if !hash::check(&password, &admin.password.0).await {
                let mut admin = admin;
                admin.update().password(hash::make(&password).await?).await?;
            }
        }
        (Some(_), None) => {}
        (None, Some(password)) => {
            make_admin(&password).await?;
        }
        (None, None) => {
            if User::query().count().await? == 0 {
                let password = laravel::str::random(24);
                make_admin(&password).await?;
                tracing::warn!("Sign in to Wiretap as {EMAIL} with the password {password}, or set WIRETAP_PASSWORD");
            }
        }
    }
    Ok(())
}

async fn make_admin(password: &str) -> laravel::Result<User> {
    create!(User {
        name: "Admin".to_owned(),
        email: EMAIL.to_owned(),
        password: hash::make(password).await?,
    })
    .await
}
