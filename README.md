# Wiretap

One inspector for Laravel applications in PHP, Rust and Go: requests, queries, jobs, mail, logs, errors and uptime, on a server of your
own. Wiretap runs in one Docker container, so the data stays with you. A request that goes through PHP, Rust and Go apps shows as
one trace.

![A request on the time line, its N+1 loop marked, and the query picked](docs/screenshots/trace.png)

## What it does

- A time line of everything a request, job, command or scheduled task did: queries, cache, outgoing calls, mail, logs, exceptions
- N+1 loops, duplicate and slow queries marked
- Look at a value from your code without printing it: `wiretap($value)`, `wiretap!(value)`, `wiretap.Dump(ctx, value)`
- A mail catcher on SMTP port 1025; mail from a PHP app is linked to the trace that sent it
- Uptime, certificates, domains and heartbeats watched, with alerts in Telegram, Slack and Microsoft Teams
- OpenTelemetry over HTTP on port 4318, for applications without an adapter

![One request through a PHP, a Rust and a Go app, as one trace on the time line](docs/screenshots/chain.png)

## Run the server

```bash
docker run -d --name wiretap -p 8080:8080 -p 9090:9090 -p 4318:4318 -p 1025:1025 \
  -v wiretap:/data -e WIRETAP_PASSWORD=change-me ghcr.io/axvilab/wiretap
```

Open <http://localhost:8080> and sign in as `admin@wiretap.local` with that password.

## Connect an application

| Framework | Install |
|---|---|
| Laravel 12 or 13, PHP 8.2+ | `composer require axvilab/wiretap-laravel` |
| [Laravel Rust](https://github.com/laravel/rust-framework) 0.5 | `cargo add wiretap-laravel`, then `providers.add(wiretap_laravel::Wiretap)` |
| [Laravel Go](https://github.com/laravel/go-framework) 0.4 or later | `go get github.com/axvilab/wiretap-laravel-go`, then three lines in `bootstrap/app.go` |

Then in `.env`:

```env
WIRETAP_ENABLED=true
WIRETAP_URL=http://localhost:9090/ingest
```

Each adapter has its repository: [PHP](https://github.com/axvilab/wiretap-laravel), [Rust](https://github.com/axvilab/wiretap-laravel-rs), [Go](https://github.com/axvilab/wiretap-laravel-go).

| | |
|---|---|
| ![What's wrong now: the last 24 hours](docs/screenshots/home.png) | ![A caught mail with the trace that sent it](docs/screenshots/mail.png) |

## Documentation

- [Run the server](docs/start/installation.md) and [connect an application](docs/start/adapters.md)
- [Traces](docs/guide/traces.md), [mail](docs/guide/mail.md), [watching sites](docs/guide/monitoring.md), [OpenTelemetry](docs/guide/opentelemetry.md)
- [Configuration](docs/reference/configuration.md) and [the read API](docs/reference/read-api.md)
- [Security](docs/further/security.md), before others can reach the server
- [Upgrading from 0.1](docs/further/upgrading.md)

## What it is made of

The server is written with [Laravel Rust](https://laravel.com/rust) and keeps its data in [DuckDB](https://duckdb.org), a database in
one file. The web interface is built with [Navis](https://github.com/axvilab/navis-rs).

## From the author

Curious about Rust? I wrote books for Laravel developers:
[Rust for Laravel Developers](https://leanpub.com/rust-for-laravel-developers),
[Loco for Laravel Developers](https://leanpub.com/loco-for-laravel-developers) and
[Laravel Rust in Practice](https://leanpub.com/laravel-rust-in-practice).
More tools and posts on [axvi.dev](https://axvi.dev).

## License

MIT License. See [LICENSE](LICENSE) for details.
