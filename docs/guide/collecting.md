---
title: What the PHP package collects
summary: Choose which events the PHP package collects, leave out the noise and hide private fields.
order: 6
---

# What the PHP package collects

The Rust and Go adapters list what they collect, and how to leave things out, in their READMEs:
[Rust](https://github.com/axvilab/wiretap/blob/master/rust/wiretap-laravel/README.md),
[Go](https://github.com/axvilab/wiretap/blob/master/go/wiretap-laravel/README.md).

```bash
php artisan vendor:publish --tag=wiretap-config
```

makes `config/wiretap.php`, with a part for each kind of event.

## Turn a kind off

```php
'cache' => [
    'enabled' => false,
],
```

| Kind | What is kept |
|---|---|
| `requests` | method, address, status, time, headers, body |
| `queries` | SQL, values, time |
| `exceptions` | class, message, place, the stack |
| `jobs` | class, queue, status, data |
| `mail` | to, from, subject, text, attachments |
| `cache` | key, hit or miss, writes |
| `notifications` | channel, class, who to |
| `http_client` | calls to other services and their answers |
| `auth` | sign-ins, sign-outs, failed attempts |
| `commands`, `schedule` | what ran and how it ended |
| `gate` | what was asked and the answer |
| `dumps`, `validation`, `transactions`, `logs` | as their names say |
| `models` | created, updated, deleted |
| `views`, `broadcasts` | name and data |

## Leave some out

`ignore` takes names with `*`:

```php
'queries' => [
    'enabled' => true,
    'ignore' => ['select * from sessions*'],
],
```

It is the address for a request, the SQL for a query and the class for a job.

## Keep less of each

`body`, `payload`, `data`, `context` and `response_body` say how much is kept:

| Value | What is kept |
|---|---|
| `'all'` | everything |
| `'keys'` | the names of the fields, without values |
| `['user', 'order']` | only these |
| `'none'` | nothing |

```php
'views' => [
    'enabled' => true,
    'ignore' => ['errors.*'],
    'data' => 'none',
    'overrides' => [
        'emails.*' => ['user', 'order'],
    ],
],
```

## Hide secrets

```php
'mask_fields' => [
    '*password*',
    '*token*',
    '*secret*',
    '*api_key*',
    '*apikey*',
    'authorization',
    'proxy-authorization',
    'cookie',
    'set-cookie',
    'php-auth-pw',
    '*credit_card*',
    '*card_number*',
    'cvv',
    'cvc',
],
```

A field whose name matches one of these has its whole value replaced with `***` before it leaves the application. `*` stands for anything,
the case of letters doesn't matter, and `-` and `_` are the same, so `*api_key*` also hides the `X-Api-Key` header.

It applies everywhere data is collected, at any depth:

- the headers and body of a request, and the query values of the URL of an outgoing call;
- the headers and the JSON or form body of an outgoing call and of its answer;
- query values, when the SQL compares or inserts them into a column with such a name (`where "remember_token" = ?`,
  `insert into users (email, password) ...`);
- log context, view data, the data of jobs, notifications and broadcasts.

Exceptions are sent without the arguments of each call in their stack. Text that isn't split into fields, such as a dump or the body of an
email, is sent as it is. Add the names of what is private in your application.
