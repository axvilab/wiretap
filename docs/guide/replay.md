---
title: Run it again
summary: Repeat a request, retry a failed job or run a command again from Wiretap.
order: 4
---

# Run it again

From its page in Wiretap you can send a request again, retry a failed job, start a job with other data, repeat a broadcast or run an artisan
command.

## Turn it on

It is off at first. In the application:

```env
WIRETAP_REPLAY_ENABLED=true
```

```bash
php artisan wiretap:replay-secret
```

writes a secret into `.env` as `WIRETAP_REPLAY_SECRET`. Give the server the same one, and say where the application is:

```env
WIRETAP_REPLAY_SECRET=wt_...
WIRETAP_APP_URL=http://app:8000
```

## Before you do it in production

**Whoever has the secret can run jobs and artisan commands in your application.** Turn it on in production only if you need it. Then keep the server behind
[a password](../start/production.md) and away from the internet.

A repeated request does again what it did: an order is placed twice and an email is sent twice.
