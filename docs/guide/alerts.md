---
title: Alerts
summary: Get a message in Telegram, Slack or Microsoft Teams when something breaks.
order: 7
---

# Alerts

On the **Monitoring** page add a channel, Telegram, Slack or Microsoft Teams, and send yourself a test. Then add rules:

| Rule | When it writes |
|---|---|
| Exception | the application failed |
| Site Down | a site doesn't answer |
| SSL Expiry | a certificate is near its end |
| Domain Expiry | a domain is near its end |
| Schedule Missed | a task didn't run |

Each rule has a pause: after one message it keeps quiet for that long, so a hundred errors are one message.

The log on the same page has everything that was sent.
