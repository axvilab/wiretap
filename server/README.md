# Wiretap server

The Wiretap server, written with [Laravel Rust](https://laravel.com/rust) and
[laravel-duckdb](https://crates.io/crates/laravel-duckdb). It takes traces from apps, stores them in
DuckDB, catches mail, watches sites, and shows it all in a web interface built with
[Navis](https://github.com/axvilab/navis-rs) and through a read API.

How to run and use it is in the [documentation](../docs/index.md): [running it](../docs/start/installation.md),
[configuration](../docs/reference/configuration.md), [the read API](../docs/reference/read-api.md). The format the
adapters send is [format v2](docs/ingest-v2.md).

## Ports

| Port | Variable | What |
| --- | --- | --- |
| 8080 | `WIRETAP_WEB_PORT` | the web interface at `/admin`, the read API under `/api`, `/up` |
| 9090 | `WIRETAP_INGEST_PORT` | `POST /ingest`: Wiretap's format, v1 and v2; `/heartbeat/{token}` |
| 4318 | `WIRETAP_OTLP_PORT` | `POST /v1/traces`: OpenTelemetry over HTTP, protobuf or JSON |
| 1025 | `WIRETAP_SMTP_PORT` | SMTP: catches the mail apps send |

The ingest ports answer at once and never wait for the database. Payloads wait in memory, then
on disk in `WIRETAP_SPOOL_PATH`, until they are written; one that can't be read goes to
`rejected/` there, with the reason in a `.reason` file beside it. With `WIRETAP_REDIS_URL` the server also takes payloads from the
Redis list the PHP package's `redis` driver pushes to, the same way.

## Data

`/data` in the image: `wiretap.duckdb` for traces, spans, mail and checks, `mail/` for the files
of caught mail, `wiretap.sqlite` for users, settings, sites, channels and alert rules, `app.key`
for the sign-in sessions, `spool/` for payloads waiting to be written.

## Develop

```bash
cp .env.example .env
cargo run -- migrate
cargo run
cargo test
```

The image: `docker build -t wiretap server` from the repository's root compiles the server in
Docker. CI builds the binary once and passes it in as the `build` stage instead.
