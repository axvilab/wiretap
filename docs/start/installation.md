---
title: Installation
summary: Run the Wiretap server with Docker and connect a Laravel application to it.
order: 1
---

# Installation

You need Docker, PHP 8.2 or later and Laravel 12 or 13.

## 1. The server

```bash
docker run -d --name wiretap \
  -p 8080:8080 -p 9090:9090 -p 1025:1025 \
  -v wiretap_data:/data \
  ghcr.io/axvilab/wiretap
```

| Port | What it is for |
|---|---|
| 8080 | the pages you look at |
| 9090 | takes what the application sends |
| 1025 | [catches emails](../guide/mail.md) |

## 2. The package

```bash
composer require axvi/wiretap-laravel
```

In `.env`:

```env
WIRETAP_ENABLED=true
WIRETAP_URL=http://localhost:9090/ingest
```

If Laravel runs in Docker too, put both on one network and write the server's name: `http://wiretap:9090/ingest`.

## 3. Look

Open any page of your application, then <http://localhost:8080>. The request is in the list.

## If the list is empty

- `php artisan config:clear`, then try again. A cached config doesn't see the new lines.
- `WIRETAP_ENABLED` must be `true`: without it the package does nothing.
- From where Laravel runs, `curl http://localhost:9090/health` must answer. In a container `localhost` is the container itself.

Before others can reach the server, read [On a real server](production.md).
