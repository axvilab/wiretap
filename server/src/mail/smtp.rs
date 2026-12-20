//! The SMTP port, `WIRETAP_SMTP_PORT`: takes every message and keeps it, never relays one.
//!
//! Plain SMTP without TLS. `AUTH PLAIN` and `AUTH LOGIN` succeed with any name and password, so
//! an app's mailer settings work unchanged. Connections, the size of a message, recipients and
//! idle time are limited.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use smtp_proto::request::receiver::{DataReceiver, DummyDataReceiver, LineReceiver, RequestReceiver};
use smtp_proto::{
    AUTH_LOGIN, AUTH_PLAIN, EXT_8BIT_MIME, EXT_AUTH, EXT_ENHANCED_STATUS_CODES, EXT_SIZE, EhloResponse, Request,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use super::{Envelope, save};
use crate::config::Wiretap;

/// Connections served at once; more are told to come back later.
const MAX_CONNECTIONS: usize = 50;
/// Recipients of one message.
const MAX_RECIPIENTS: usize = 100;
/// How long a client may stay silent.
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// How long one connection may last.
const SESSION_TIMEOUT: Duration = Duration::from_secs(10 * 60);

static LISTENING: AtomicBool = AtomicBool::new(false);

/// What a session needs: the largest message, and where messages go.
#[derive(Clone, Debug)]
pub struct Settings {
    pub max_size: usize,
    pub directory: PathBuf,
}

/// Opens the SMTP port, once; a port that couldn't be opened is tried again on the next call.
pub async fn listen() -> laravel::Result<()> {
    if LISTENING.load(Ordering::Acquire) {
        return Ok(());
    }
    let config = laravel::config().section::<Wiretap>().clone();
    let host = config.ingest_host.as_str();
    let port = config.smtp_port;
    let listener = TcpListener::bind((host, port))
        .await
        .map_err(|error| laravel::Error::msg(format!("SMTP can't listen on {host}:{port}: {error}")))?;
    LISTENING.store(true, Ordering::Release);
    tracing::info!("SMTP listening on {host}:{port}");

    let settings = Settings {
        max_size: usize::try_from(config.mail_max_size.as_bytes()).unwrap_or(usize::MAX),
        directory: super::directory(),
    };
    let mut stopped = crate::ingest::stopping();
    laravel::task::spawn(async move {
        let permits = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        loop {
            let accepted = tokio::select! {
                _ = stopped.wait_for(|stop| *stop) => break,
                accepted = listener.accept() => accepted,
            };
            let mut stream = match accepted {
                Ok((stream, _)) => stream,
                Err(error) => {
                    tracing::warn!(%error, "the SMTP port can't take a connection");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            let Ok(permit) = permits.clone().try_acquire_owned() else {
                laravel::task::spawn(async move {
                    let _ = stream
                        .write_all(b"421 4.7.0 Too many connections, try again later\r\n")
                        .await;
                });
                continue;
            };
            let settings = settings.clone();
            laravel::task::spawn(async move {
                let _permit = permit;
                match tokio::time::timeout(SESSION_TIMEOUT, session(&mut stream, &settings)).await {
                    Ok(Err(error)) => tracing::debug!(%error, "an SMTP connection ended"),
                    Err(_) => {
                        let _ = stream.write_all(b"421 4.4.2 Connection open too long\r\n").await;
                    }
                    Ok(Ok(())) => {}
                }
            });
        }
        LISTENING.store(false, Ordering::Release);
    });
    Ok(())
}

/// What the session reads next.
enum Stage {
    Commands,
    /// The message after `DATA`.
    Data(DataReceiver),
    /// The rest of a message that is too large.
    Discard(DummyDataReceiver),
    /// Lines of `AUTH` still to come: the user name, the password, or both.
    Auth(LineReceiver<()>, u8),
}

/// The message being sent.
#[derive(Default)]
struct Transaction {
    from: Option<String>,
    to: Vec<String>,
}

/// One SMTP conversation, until the client quits or goes quiet.
pub async fn session<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut S, settings: &Settings) -> std::io::Result<()> {
    reply(stream, "220 wiretap ESMTP ready").await?;

    let mut commands = RequestReceiver::default();
    let mut stage = Stage::Commands;
    let mut transaction = Transaction::default();
    let mut message = Vec::new();
    let mut buffer = vec![0; 16 * 1024];

    loop {
        let Ok(read) = tokio::time::timeout(IDLE_TIMEOUT, stream.read(&mut buffer)).await else {
            return reply(stream, "421 4.4.2 Idle too long, closing").await;
        };
        let read = read?;
        if read == 0 {
            return Ok(());
        }
        let mut bytes = buffer[..read].iter();

        while bytes.len() > 0 {
            match &mut stage {
                Stage::Commands => {
                    let before = bytes.len();
                    let request = match commands.ingest(&mut bytes) {
                        Ok(request) => request.into_owned(),
                        Err(smtp_proto::Error::NeedsMoreData { .. }) => break,
                        Err(error) => {
                            reply(stream, refusal(&error)).await?;
                            if bytes.len() == before {
                                break;
                            }
                            continue;
                        }
                    };
                    match command(request, &mut transaction, settings) {
                        Next::Reply(text) => reply(stream, &text).await?,
                        Next::Data => {
                            reply(stream, "354 End data with <CR><LF>.<CR><LF>").await?;
                            message.clear();
                            stage = Stage::Data(DataReceiver::new());
                        }
                        Next::Auth(prompt, lines) => {
                            reply(stream, prompt).await?;
                            stage = Stage::Auth(LineReceiver::new(()), lines);
                        }
                        Next::Quit => return reply(stream, "221 2.0.0 Bye").await,
                    }
                }
                Stage::Data(receiver) => {
                    let complete = receiver.ingest(&mut bytes, &mut message);
                    if message.len() > settings.max_size {
                        message = Vec::new();
                        if complete {
                            transaction = Transaction::default();
                            stage = Stage::Commands;
                            reply(stream, "552 5.3.4 Message too large").await?;
                        } else {
                            stage = Stage::Discard(DummyDataReceiver::new_data(receiver));
                        }
                    } else if complete {
                        let envelope = Envelope {
                            from: transaction.from.take().unwrap_or_default(),
                            to: std::mem::take(&mut transaction.to),
                        };
                        let raw = std::mem::take(&mut message);
                        stage = Stage::Commands;
                        match save(&settings.directory, &envelope, raw).await {
                            Ok(id) => reply(stream, &format!("250 2.0.0 Ok: queued as {id}")).await?,
                            Err(error) => {
                                tracing::error!(%error, "a caught mail can't be stored");
                                reply(stream, "451 4.3.0 The mail can't be stored now").await?;
                            }
                        }
                    }
                }
                Stage::Discard(receiver) => {
                    if receiver.ingest(&mut bytes) {
                        transaction = Transaction::default();
                        stage = Stage::Commands;
                        reply(stream, "552 5.3.4 Message too large").await?;
                    }
                }
                Stage::Auth(line, left) => {
                    if line.ingest(&mut bytes) {
                        *left -= 1;
                        if *left == 0 {
                            stage = Stage::Commands;
                            reply(stream, "235 2.7.0 Authentication succeeded").await?;
                        } else {
                            line.buf.clear();
                            reply(stream, "334 UGFzc3dvcmQ6").await?;
                        }
                    }
                }
            }
        }
    }
}

/// What a command leads to.
enum Next {
    Reply(String),
    Data,
    /// A prompt, then the lines still to read.
    Auth(&'static str, u8),
    Quit,
}

fn command(request: Request<String>, transaction: &mut Transaction, settings: &Settings) -> Next {
    let ok = |text: &str| Next::Reply(text.to_owned());
    match request {
        Request::Ehlo { .. } => {
            *transaction = Transaction::default();
            let mut ehlo = EhloResponse::new("wiretap");
            ehlo.capabilities = EXT_SIZE | EXT_8BIT_MIME | EXT_AUTH | EXT_ENHANCED_STATUS_CODES;
            ehlo.auth_mechanisms = AUTH_PLAIN | AUTH_LOGIN;
            ehlo.size = settings.max_size;
            let mut text = Vec::new();
            let _ = ehlo.write(&mut text);
            Next::Reply(String::from_utf8_lossy(&text).trim_end().to_owned())
        }
        Request::Helo { .. } => {
            *transaction = Transaction::default();
            ok("250 wiretap")
        }
        Request::Mail { from } => {
            if from.size > settings.max_size {
                return ok("552 5.3.4 Message too large");
            }
            *transaction = Transaction {
                from: Some(from.address),
                to: Vec::new(),
            };
            ok("250 2.1.0 Ok")
        }
        Request::Rcpt { to } => {
            if transaction.from.is_none() {
                return ok("503 5.5.1 Send MAIL first");
            }
            if transaction.to.len() >= MAX_RECIPIENTS {
                return ok("452 4.5.3 Too many recipients");
            }
            transaction.to.push(to.address);
            ok("250 2.1.5 Ok")
        }
        Request::Data => {
            if transaction.from.is_none() || transaction.to.is_empty() {
                return ok("503 5.5.1 Send MAIL and RCPT first");
            }
            Next::Data
        }
        Request::Auth {
            mechanism,
            initial_response,
        } => match (mechanism, initial_response.is_empty()) {
            (AUTH_PLAIN, false) => ok("235 2.7.0 Authentication succeeded"),
            (AUTH_PLAIN, true) => Next::Auth("334 ", 1),
            (AUTH_LOGIN, false) => Next::Auth("334 UGFzc3dvcmQ6", 1),
            (AUTH_LOGIN, true) => Next::Auth("334 VXNlcm5hbWU6", 2),
            _ => ok("504 5.5.4 Use AUTH PLAIN or LOGIN"),
        },
        Request::Rset => {
            *transaction = Transaction::default();
            ok("250 2.0.0 Ok")
        }
        Request::Noop { .. } => ok("250 2.0.0 Ok"),
        Request::Vrfy { .. } => ok("252 2.5.0 Cannot verify, but will take the message"),
        Request::Quit => Next::Quit,
        _ => ok("502 5.5.1 Command not implemented"),
    }
}

fn refusal(error: &smtp_proto::Error) -> &'static str {
    match error {
        smtp_proto::Error::UnknownCommand => "500 5.5.1 Unknown command",
        smtp_proto::Error::ResponseTooLong => "500 5.5.2 Line too long",
        smtp_proto::Error::InvalidSenderAddress => "501 5.1.7 Bad sender address",
        smtp_proto::Error::InvalidRecipientAddress => "501 5.1.3 Bad recipient address",
        _ => "501 5.5.4 Syntax error",
    }
}

async fn reply<S: AsyncWrite + Unpin>(stream: &mut S, text: &str) -> std::io::Result<()> {
    stream.write_all(text.as_bytes()).await?;
    stream.write_all(b"\r\n").await?;
    stream.flush().await
}
