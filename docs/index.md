---
title: Wiretap
summary: One inspector for Laravel applications in PHP, Rust and Go, on a server of your own.
order: 1
---

# Wiretap

Wiretap shows what your Laravel application does: each request, job, command and scheduled task with its queries, cache calls, outgoing
requests, mail, logs and errors on one time line. It catches the mail your application sends and watches your sites. It runs in one
Docker container on your own server, so the data stays with you.

![A request on the time line: its queries, the N+1 loop marked, and the query picked](screenshots/trace.png)

## Two parts

- **The server**, one Docker image. It takes the data, keeps it in [DuckDB](https://duckdb.org) and shows it in the browser.
- **An adapter** in your application that sends what happens to the server:
  [PHP](start/adapters.md#php), [Rust](start/adapters.md#rust) or [Go](start/adapters.md#go). An application with OpenTelemetry can
  [send without one](guide/opentelemetry.md).

## What it does

- [Shows a trace](guide/traces.md): a request and everything it did, with N+1 loops, duplicate and slow queries marked.
- [Retries a failed job](guide/retry.md) of a PHP app from its trace page.
- [Takes a value out of your code](guide/helper.md) without printing it.
- [Catches mail](guide/mail.md) sent to its SMTP port, and links mail from a PHP app to the trace that sent it.
- [Reads a Redis list](guide/redis.md) the PHP package pushes to, when the app can't reach the server.
- [Watches your sites](guide/monitoring.md): uptime, certificates, domains and heartbeats, with alerts in Telegram, Slack or Microsoft Teams.

## Begin here

[Run the server](start/installation.md), then [connect an application](start/adapters.md).
