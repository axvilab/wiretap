---
title: Mail
summary: Catch every email in development, and see what was really sent in production.
order: 3
---

# Mail

## Catch them, in development

Point Laravel at Wiretap. No email leaves your machine:

```env
MAIL_MAILER=smtp
MAIL_HOST=localhost
MAIL_PORT=1025
```

**Mail** shows each as its reader would see it, with the text version and the attachments.

## Keep a copy, in production

Leave your mailer as it is: Postmark, SES or any other. The emails go out as always, and Wiretap keeps a copy of each: who it went to, the subject, the text,
and which request or job sent it.

To keep none, set `'mail' => ['enabled' => false]` in [the config](collecting.md).
