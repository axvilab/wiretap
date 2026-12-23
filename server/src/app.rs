use laravel::Application;
use laravel::foundation::ApplicationBuilder;
use laravel::model;
use laravel::prelude::*;
use laravel_duckdb::{DuckDbRegistrar, RegistersDuckDb, Retention};

use crate::config::Wiretap;
use crate::models::User;
use crate::{admin, ingest, mail, monitor, routes, storage};

laravel::db::migrations!(fn migrations = "database/migrations");
laravel_duckdb::migrations!(fn duck_migrations = "database/duckdb");

/// The tables of the DuckDB file and the column that holds each row's time. `mails` has a tick
/// of its own, which removes their files too.
const TIMED_TABLES: [(&str, &str); 3] = [
    ("traces", "started_at"),
    ("spans", "started_at"),
    ("checks", "checked_at"),
];

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .duckdb(|duck| {
            duck.migrations(duck_migrations()).compaction(1.week());
        })
        .with_config(|config, env| {
            let wiretap = config.section::<Wiretap>();
            let has_password = wiretap.password.as_deref().is_some_and(|password| !password.is_empty());
            let web_port = wiretap.web_port;
            let key_path = wiretap.key_path.clone();
            // Without a password, the read API and the UI are for this machine only.
            if env.get::<String>("SERVER_HOST").is_none() {
                config.server.host = if has_password { "0.0.0.0" } else { "127.0.0.1" }.to_owned();
            }
            if env.get::<String>("SERVER_PORT").is_none() {
                config.server.port = web_port;
            }
            // Sessions need a key; without `APP_KEY` one is made once and kept in a file.
            if config.app.key.as_deref().is_none_or(str::is_empty) {
                config.app.key = Some(admin::key(&key_path));
            }
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_providers(|providers| {
            providers.add(admin::panel());
        })
        .with_services(|app| {
            let days = app.config().section::<Wiretap>().retention_days;
            if days > 0 {
                for (table, column) in TIMED_TABLES {
                    app.duckdb()
                        .retention(Retention::table(table).column(column).keep(i64::from(days).days()));
                }
            }
        })
        .with_routing(|routing, _| {
            routing.api(routes::api::routes).web(routes::web::routes).health("/up");
        })
        .with_ticks(|ticks, _| {
            // Gives the panel's first user the password of `WIRETAP_PASSWORD`, or one made up.
            ticks
                .every((10 * 365 * 24).hours(), admin::sign_in::prepare)
                .name("wiretap-sign-in")
                .immediately()
                .when(|host| host.is_server());
            // Opens the ingest ports as the server starts, and again if one couldn't be opened.
            ticks
                .every(1.minutes(), ingest::listen)
                .name("wiretap-listen")
                .immediately()
                .when(|host| host.is_server());
            // Starts reading the Redis list, when one is configured; the reader reconnects itself.
            ticks
                .every(1.minutes(), ingest::redis::read)
                .name("wiretap-redis")
                .immediately()
                .when(|host| host.is_server());
            // Opens the SMTP port the same way.
            ticks
                .every(1.minutes(), mail::listen)
                .name("wiretap-smtp")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.hours(), mail::prune)
                .name("wiretap-mail-retention")
                .when(|host| host.is_server());
            // Never comes due on its own: runs once, as the server stops.
            ticks
                .every((10 * 365 * 24).hours(), ingest::stop)
                .name("wiretap-stop")
                .when(|host| host.is_server())
                .run_on_shutdown();
            ticks
                .every(200.milliseconds(), ingest::drain)
                .name("wiretap-drain")
                .immediately()
                .when(|host| host.is_server());
            // Starts the site checks that are due; each runs in a task of its own.
            ticks
                .every(5.seconds(), monitor::tick)
                .name("wiretap-monitor")
                .when(|host| host.is_server());
            ticks
                .every(5.minutes(), storage::sample)
                .name("wiretap-sample")
                .when(|host| host.is_server());
            ticks
                .every(1.minutes(), storage::enforce_max_size)
                .name("wiretap-max-size")
                .when(|host| host.is_server());
        })
}

pub fn create() -> Application {
    configure().create()
}
