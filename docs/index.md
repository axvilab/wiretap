---
title: Wiretap
summary: See every request, query, job and email of a Laravel application on a server of your own.
order: 1
---

# Wiretap

Wiretap shows what your Laravel application does: each request with its queries, jobs, emails and errors in one tree. It runs on your own
server, so the data stays with you.

![The list of what the application did: requests and commands with their status, time and queries](images/activity.webp)

## Two parts

- **The server**, one Docker container. It keeps the data, shows it, catches emails and watches your sites.
- **A package** for Laravel, `axvi/wiretap-laravel`, which sends what happens to the server.

## What it does

- [Shows each request as a tree](guide/traces.md), and marks repeated and slow queries.
- [Takes a value out of your code](guide/helper.md) without a trace on the page.
- [Catches emails](guide/mail.md) in development, and keeps a copy of those sent in production.
- [Runs a request or a failed job again](guide/replay.md).
- [Watches your sites](guide/monitoring.md): whether they answer, their certificates, domains and scheduled tasks.
- [Tells you](guide/alerts.md) in Telegram, Slack or Microsoft Teams.

## Begin here

[Install both parts](start/installation.md). It takes a few minutes.
