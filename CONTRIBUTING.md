# Contributing to Wiretap

## The layout

```
wiretap/
├── server/                 # the server: Laravel Rust, DuckDB, the Navis web interface
├── test-apps/              # applications the end-to-end checks drive: php, rust (OpenTelemetry),
│                           # rust-adapter, go-adapter
├── docs/                   # the documentation
└── docker-compose.yml      # the server with the PHP test app, MySQL and Redis
```

## The server

Rust 1.99. From `server/`:

```bash
cp .env.example .env
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run -- migrate && cargo run
```

DuckDB is compiled from source on the first build, which takes a while.

## The adapters

Each has a repository of its own, with its tests: [PHP](https://github.com/axvilab/wiretap-laravel),
[Laravel Rust](https://github.com/axvilab/wiretap-laravel-rs), [Laravel Go](https://github.com/axvilab/wiretap-laravel-go). The test apps
here install the published ones.

## End to end

Each check runs a server image, drives a test app, then reads what the server stored through the
read API. CI runs them all (`.github/workflows/server.yml`); locally, with the image built and
running:

```bash
docker build -t wiretap server
docker run -d --name wiretap -p 8080:8080 -p 9090:9090 -p 4318:4318 -p 1025:1025 \
  -e WIRETAP_PASSWORD=secret -e WIRETAP_INGEST_KEY=key wiretap
```

| Check | Test app | Script |
| --- | --- | --- |
| PHP package, format v2, mail | `test-apps/php` | `server/tests/e2e/php.sh` |
| Site monitoring | | `server/tests/e2e/monitor.sh` |
| OpenTelemetry | `test-apps/rust` | `server/tests/e2e/otlp.sh` |
| Rust adapter | `test-apps/rust-adapter` | `test-apps/rust-adapter/e2e.sh` |
| Go adapter | `test-apps/go-adapter` | `test-apps/go-adapter/e2e.sh` |

The scripts need `curl` and `jq`, and `WIRETAP_PASSWORD` set to the server's. The routes each test
app is driven with are in the workflow's "Use the ... test app" steps.

## Trying it by hand

```bash
docker compose up -d --build
docker compose exec app bash run-routes.sh http://localhost:8000
```

Wiretap is at <http://localhost:8080> (`admin@wiretap.local`, password `wiretap`), the PHP test
app at <http://localhost:8000>. `LARAVEL=^13.0 docker compose up -d` runs the app on Laravel 13.

## Docs

Pages are in `docs/`, one file a page, each starting with `title`, `summary` and `order`. Links
between pages are relative and end in `.md`; links to files outside `docs/` are full GitHub URLs.
