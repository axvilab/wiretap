---
title: Read API
summary: Read traces, mail, sites and checks from Wiretap over HTTP, and manage sites, channels and alerts.
order: 2
---

# Read API

The web port (8080) answers under `/api` with JSON. Send `Authorization: Bearer <WIRETAP_PASSWORD>`. Without `WIRETAP_PASSWORD` the port
listens on `127.0.0.1` only.

```bash
curl -H "Authorization: Bearer $WIRETAP_PASSWORD" http://localhost:8080/api/traces?limit=20
```

| Route | |
|---|---|
| `GET /api/traces?limit=50` | the newest traces, newest first, up to 500 |
| `GET /api/traces/{trace_id}` | the traces of that id, their spans as a tree, and linked jobs |
| `GET /api/mails?limit=50` | the newest mail, newest first, up to 500, without the bodies |
| `GET /api/mails/{id}` | a mail: from, to, cc, bcc, subject, headers, text and HTML, attachments |
| `GET /api/mails/{id}/attachments/{n}` | the `n`th attachment, from 0, as a download |
| `GET /api/mails/{id}/raw` | the message as it came, as an `.eml` file |
| `GET /api/sites`, `POST /api/sites` | the watched sites, and a new one |
| `GET`, `PATCH`, `DELETE /api/sites/{id}` | a site with where each check stands and its uptime |
| `GET /api/sites/{id}/checks?kind=uptime&limit=100` | its newest checks, newest first, of one kind or all, up to 1000 |
| `GET /api/channels`, `POST /api/channels` | where alerts go: Telegram, Slack, Teams |
| `GET`, `PATCH`, `DELETE /api/channels/{id}` | a channel, its secrets masked |
| `POST /api/channels/{id}/test` | sends a test message; `502` with the reason when it fails |
| `GET /api/alerts`, `POST /api/alerts`, `DELETE /api/alerts/{id}` | which channel hears about which site and check |
| `GET /api/status` | payloads taken, written, rejected and dropped, and the size of the data and of the mail files |
| `GET /up` | health check, without a password |

## A site

```json
{"name": "Shop", "url": "https://shop.example.com/", "uptime": true, "certificate": true, "domain": true,
 "interval_seconds": 60, "timeout_seconds": 10, "expected_status": null, "keyword": null, "confirm_checks": 2,
 "heartbeat": false, "heartbeat_interval_seconds": 3600, "heartbeat_grace_seconds": 300}
```

Only `name` is required, and an update may send only the fields it changes. The uptime, certificate and domain checks need a `url`,
`http` or `https` only, without a user name or password in it. Answers add `heartbeat_token`, `states` (where each check stands) and
`uptime`, the share of passed uptime checks in percent over `24h`, `7d` and `30d`. Turning a check off, or changing the URL, starts its
state over.

## A channel and an alert

```json
{"name": "Team", "kind": "telegram", "token": "<bot token>", "chat_id": "-1001234567890"}
{"name": "Ops", "kind": "slack", "webhook_url": "https://hooks.slack.com/services/..."}
{"name": "Ops", "kind": "teams", "webhook_url": "https://....webhook.office.com/..."}

{"channel_id": 1, "site_id": null, "kind": null}
```

Deleting a site or a channel deletes its alerts; deleting a site deletes its checks.

## Sending data

The ingest port takes Wiretap's own format, which the adapters send:
[format v2](https://github.com/axvilab/wiretap/blob/master/server/docs/ingest-v2.md).
