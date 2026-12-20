---
title: Retry a failed job
summary: Retry a failed job of a Laravel application from Wiretap.
order: 4
---

# Retry a failed job

The package gives the server one route, `POST /_wiretap/retry-job`. It takes the id or uuid of a failed job and runs Laravel's own
`queue:retry` for it. The job's data comes from the application's failed jobs table, never from the caller, and nothing else can be run
through it.

## Turn it on

It is on in the `local` environment. Anywhere else it is on only with:

```env
WIRETAP_REPLAY_ENABLED=true
```

and `WIRETAP_REPLAY_ENABLED=false` turns it off everywhere. It also needs a secret:

```bash
php artisan wiretap:replay-secret
```

writes one into `.env` as `WIRETAP_REPLAY_SECRET`. A call without the same secret in the `X-Wiretap-Secret` header is refused, and the
route takes at most 30 calls a minute.

## Before you do it in production

A retried job does again what it did: an order is processed twice and an email is sent twice.
