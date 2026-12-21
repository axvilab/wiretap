//! A small Laravel Rust app that sends its traces to Wiretap with the `wiretap-laravel` crate.

mod commands;
mod jobs;
mod routes;
mod schedule;

use laravel::Application;
use laravel::foundation::ApplicationBuilder;
use laravel::http::client::Client;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_providers(|providers| {
            providers.add(wiretap_laravel::Wiretap);
        })
        .with_services(|app| {
            app.instance(wiretap_laravel::http(Client::new()));
        })
        .with_migrations(migrations())
        .with_routing(|routing, _| {
            routing.api(routes::routes).health("/up");
        })
}
