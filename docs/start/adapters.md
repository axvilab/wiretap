---
title: Connect an application
summary: Install the Wiretap adapter for Laravel in PHP, Laravel Rust or Laravel Go and point it at the server.
order: 2
---

# Connect an application

An adapter records what the application does and sends it to the server's port 9090, gzipped, when each request, job, command or
scheduled task ends. All three are turned on with the same two lines in `.env`:

```env
WIRETAP_ENABLED=true
WIRETAP_URL=http://localhost:9090/ingest
```

If the server has an [ingest key](../further/security.md#the-ingest-key), add `WIRETAP_INGEST_KEY` with the same value. When the
application runs in Docker too, put both on one network and use the server's name: `http://wiretap:9090/ingest`.

A request that comes with a `traceparent` header joins the caller's trace, and a job joins the trace of the request that queued it, in
all three.

## PHP

For Laravel 12 or 13 on PHP 8.2 or later.

```bash
composer require axvilab/wiretap-laravel
```

There is nothing else to set up: the package registers itself. It records requests, queries with their values, exceptions, jobs, mail,
cache calls, notifications, outgoing HTTP calls, sign-ins, gates, dumps, validation errors, transactions, commands, scheduled tasks, logs,
model events, views and broadcasts. Each kind can be turned off or trimmed: [What the PHP package collects](../guide/collecting.md).
Its README: [php/README.md](https://github.com/axvilab/wiretap/blob/master/php/README.md).

## Rust

For [Laravel Rust](https://github.com/laravel/rust-framework) 0.4.

```bash
cargo add wiretap-laravel
```

Add the provider in `src/app.rs`:

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(wiretap_laravel::Wiretap);
    })
```

To pass the trace on to the services it calls, register the app's HTTP client with `wiretap_laravel::http`:

```rust
.with_services(|app| {
    app.instance(wiretap_laravel::http(laravel::http::client::Client::new()));
})
```

It records requests, queries with the file and line that made them, transactions, exceptions, validation errors, jobs, commands,
scheduled tasks, cache calls, outgoing HTTP calls, mail, views and logs. What Laravel Rust gives no hook for, such as query values and
mail content, is listed in its README: [rust/wiretap-laravel](https://github.com/axvilab/wiretap/blob/master/rust/wiretap-laravel/README.md).

## Go

For [Laravel Go](https://github.com/laravel/go-framework) 0.4.

```bash
go get github.com/axvilab/wiretap/go/wiretap-laravel
```

Add three lines to the options in `bootstrap/app.go`:

```go
import "github.com/axvilab/wiretap/go/wiretap-laravel"

func Options() laravel.Options {
	return laravel.Options{
		Packages:      []laravel.Package{wiretap.New()},
		QueryListener: wiretap.Queries,
		HTTP:          wiretap.HTTP,
		// ...
	}
}
```

It records requests, queries with the file and line that made them, transactions, exceptions, validation errors, jobs, commands,
scheduled tasks, cache calls, outgoing HTTP calls, mail and logs. What Laravel Go gives no hook for is listed in its README:
[go/wiretap-laravel](https://github.com/axvilab/wiretap/blob/master/go/wiretap-laravel/README.md).

## Without an adapter

A Laravel Rust or Laravel Go application with OpenTelemetry turned on can send its traces to port 4318 instead:
[OpenTelemetry](../guide/opentelemetry.md).

## If nothing arrives

- `WIRETAP_ENABLED` must be `true`: without it an adapter does nothing. In PHP, run `php artisan config:clear` after changing `.env`.
- From where the application runs, `curl -X POST http://localhost:9090/ingest` must answer. Inside a container `localhost` is the
  container itself.
- `401` from the server means a wrong `WIRETAP_INGEST_KEY`.
- The server's `GET /api/status` counts what it took, wrote, rejected and dropped: [read API](../reference/read-api.md).
