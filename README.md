# Wiretap

See what your Laravel application does: each request with its queries, jobs, emails and errors in one tree. Wiretap runs on your own server,
in one Docker container, so the data stays with you.

![The list of what the application did](docs/images/activity.webp)

## Features

- A tree of everything a request, job, command or scheduled task did
- N+1, repeated and slow queries marked
- `wiretap($value)`: look at a value without changing the page
- A mail catcher for development, and copies of emails sent in production
- Requests and failed jobs run again from the browser
- Uptime, certificates, domains and scheduled tasks watched
- Alerts in Telegram, Slack and Microsoft Teams

## Quick start

```bash
docker run -d --name wiretap \
  -p 8080:8080 -p 9090:9090 -p 1025:1025 \
  -v wiretap_data:/data \
  ghcr.io/axvilab/wiretap

composer require axvi/wiretap-laravel
```

```env
WIRETAP_ENABLED=true
WIRETAP_URL=http://localhost:9090/ingest
```

Open a page of your application, then <http://localhost:8080>.

**Before others can reach the server**, set a password and a key: [On a real server](docs/start/production.md).

## Documentation

- [Installation](docs/start/installation.md)
- [Traces](docs/guide/traces.md)
- [Mail](docs/guide/mail.md)
- [What is collected](docs/guide/collecting.md), and how to hide private fields
- [Watching your sites](docs/guide/monitoring.md) and [alerts](docs/guide/alerts.md)
- [Settings](docs/reference/settings.md)
- [Every page](docs/index.md)

## What it is made of

The server is written in Go and keeps its data in [DuckDB](https://duckdb.org), a database in one file. The pages are Vue 3, built into the program. The
package needs PHP 8.2 and Laravel 12 or 13.

## From the author

Curious about Rust? I wrote two books for Laravel developers:
[Rust for Laravel Developers](https://leanpub.com/rust-for-laravel-developers) and
[Loco for Laravel Developers](https://leanpub.com/loco-for-laravel-developers).
More tools and posts on [axvi.dev](https://axvi.dev).

## License

MIT License. See [LICENSE](LICENSE) for details.
