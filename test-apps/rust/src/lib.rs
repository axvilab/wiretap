//! A small Laravel Rust app that sends its traces to Wiretap over OpenTelemetry.

mod jobs;
mod routes;

use laravel::Application;
use laravel::foundation::ApplicationBuilder;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_routing(|routing, _| {
            routing.api(routes::routes).health("/up");
        })
}
