---
title: What the PHP package collects
summary: Choose which events the PHP package collects, leave out the noise and hide private fields.
order: 8
---

# What the PHP package collects

The Rust and Go adapters list what they collect, and how to leave things out, in their READMEs:
[Rust](https://github.com/axvilab/wiretap-laravel-rs),
[Go](https://github.com/axvilab/wiretap-laravel-go).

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

## Queries without values

```php
'queries' => [
    'enabled' => true,
    'ignore' => [],
    'bindings' => 'none',
],
```

`'bindings'` is `'all'` unless you change it: values are sent, except those of [secret columns](#hide-secrets). With `'none'` no value of
a query is sent. Strings in single quotes and numbers written into the SQL itself become `?`, in the text of database errors too.

Without values each query of a loop counts as different, so an N+1 loop is still found ([Traces](traces.md#what-is-marked)); duplicates
are not.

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
- query values, when the SQL compares them with a column of such a name or writes them there: `where "remember_token" = ?`,
  `lower(email) = ?`, `"email"::text ilike ?`, `"data"->>'email' = ?`, `insert into users (email, password) ...`;
- the fields of a query value that is JSON, and the same text beside another column, as in a search over a name and an email;
- log context, view data, the data of jobs, notifications and broadcasts.

A query value with no column near it, such as `select ?`, is masked when the SQL has a secret name anywhere. An insert that doesn't name
its columns (`insert into users values (?, ?)`) says nothing about its values, so they are sent; so is a value written into the SQL
itself (`where email = 'ann@example.com'`). `'bindings' => 'none'` hides both.

The text of a database error is sent without values, whatever the settings: the SQL keeps its `?`, and `Key (email)=(ann@example.com)
already exists` becomes `Key (email)=(***) already exists`. The SQLSTATE and the names of tables, columns and constraints stay. This
goes for exceptions, failed jobs and log lines. A log line that has only the text of the error, without the exception in its context,
loses the SQL as well.

Exceptions are sent without the arguments of each call in their stack. An object in the log context, such as a model, is masked by the names of its
fields too. Text that isn't split into fields, such as a dump or the body of an
email, is sent as it is. Add the names of what is private in your application.
