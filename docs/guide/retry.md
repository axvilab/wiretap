---
title: Retrying a failed job
summary: Put a failed job of a PHP app back on its queue from the trace page, with the app's own queue:retry.
order: 7
---

# Retrying a failed job

A job of a PHP app whose last attempt failed shows **Failed job** on its trace page, with a **Retry…** button; the **Failed** tab
of **Jobs** has the same **Retry…** beside each such job. The button asks first; **Retry the job** then asks the app to run
`queue:retry` for that one job. The app puts it back on its queue with the payload it kept, so what the job does happens again:
mails it sends, charges it makes.

Wiretap says what came of it: the job is back on the queue, the app has no such failed job (retried or deleted already), the app
refused (and why), or the app can't be reached.

## Set it up

On the server:

```dotenv
WIRETAP_APP_URL=https://app.example.com
WIRETAP_REPLAY_SECRET=wt_...
```

In the app, the same secret. `php artisan wiretap:replay-secret` makes one and writes it, with `WIRETAP_REPLAY_ENABLED=true`, into
`.env`:

```dotenv
WIRETAP_REPLAY_SECRET=wt_...
# On in the local environment without it; anywhere else it must say true
WIRETAP_REPLAY_ENABLED=true
```

The app's failed jobs must be kept by uuid, Laravel's default `database-uuids` failed job driver.

## What the app checks

The server calls `POST {WIRETAP_APP_URL}/_wiretap/retry-job` with `X-Wiretap-Secret` and `{"id": "<the job's uuid>"}`. The app:

- has the route only where retrying is on: in the `local` environment, or with `WIRETAP_REPLAY_ENABLED=true`; `false` turns it off
  everywhere;
- compares the secret in constant time, and refuses when none is set;
- takes one failed job's id or uuid, never `all` or options, and reads the job from its own failed jobs: the caller sends no payload;
- takes 30 calls a minute.

The server sends the secret to `WIRETAP_APP_URL` only and follows no redirect. Only failed jobs are retried: requests, broadcasts and
commands are not replayed.

## Rust and Go apps

Their failed jobs show the **Failed job** note without the button: Laravel Rust and Laravel Go give Wiretap no route to ask the app.
Retry them in the app, with its `queue:retry` command where it has one.
