use laravel::Application;
use laravel::foundation::ApplicationBuilder;
use laravel_duckdb::RegistersDuckDb;

/// Create a fresh application for tests.
pub fn create() -> Application {
    configure().create()
}

/// The application with an in-memory SQLite and DuckDB database for each test.
pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_NAME", "Wiretap"),
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("APP_URL", "http://localhost"),
            ("DB_CONNECTION", "sqlite"),
            ("DATABASE_URL", "sqlite::memory:"),
            ("CACHE_STORE", "memory"),
            ("QUEUE_CONNECTION", "sync"),
            ("SESSION_DRIVER", "memory"),
            // A password or key from the shell would lock the tests out
            ("WIRETAP_PASSWORD", ""),
            ("WIRETAP_INGEST_KEY", ""),
        ])
        .refresh_database()
        .refresh_duckdb()
}
