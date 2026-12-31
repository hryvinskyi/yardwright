//! Plain-text mails through the server's SMTP account: the email channel, and the letters yw writes to
//! an address that is no member's channel.
//!
//! The exchange is driven command by command, so a refusal is told by the command it answered: a
//! recipient the server does not know breaks the member's channel, while a refusal of the
//! server's own sender or login breaks nothing.

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use lettre::Message;
use lettre::address::Envelope;
use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::Error as SmtpError;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::{AsyncSmtpConnection, TlsParameters};
use lettre::transport::smtp::commands::{Data, Mail, Rcpt};
use lettre::transport::smtp::extension::ClientId;
use tokio::time::{Instant, timeout, timeout_at};

use yw_app::ports::{ChannelSender, FailureReason, Letter, Mailer, Outgoing, SendFailure};
use yw_app::public_url::PublicUrl;
use yw_domain::notify::{ChannelAddress, ChannelKind, NoticeText};

use crate::http::{CONNECT_TIMEOUT, TOTAL_TIMEOUT};
use crate::{NotifyError, Secret, address_gone, install_crypto_provider, permanent, transient};

/// How long the mail server is waited for to say goodbye.
const GOODBYE: Duration = Duration::from_secs(1);

/// The subject of a mail that carries a text of yw other than a notice.
const PLAIN_SUBJECT: &str = "A message from yw";

/// How the connection to the mail server is protected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpSecurity {
    /// TLS from the first byte.
    Tls,
    /// A plain connection that `STARTTLS` turns into TLS before anything else is sent; a server
    /// that does not offer it is refused.
    StartTls,
    /// No protection at all, which only a mail server on this machine may be reached with.
    None,
}

/// The account the server logs in to the mail server with.
#[derive(Clone, PartialEq, Eq)]
pub struct SmtpLogin {
    /// The user name.
    pub user: String,
    /// The password.
    pub password: Secret,
}

impl fmt::Debug for SmtpLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SmtpLogin")
            .field("user", &self.user)
            .field("password", &self.password)
            .finish()
    }
}

/// Where and as whom the server sends its mails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmtpSettings {
    /// The mail server's host.
    pub host: String,
    /// Its port.
    pub port: u16,
    /// How the connection is protected.
    pub security: SmtpSecurity,
    /// The account to log in with; `None` sends without logging in.
    pub login: Option<SmtpLogin>,
    /// The sender of every mail, such as `yw <yw@example.com>`.
    pub from: String,
}

/// How a connection is opened, with the TLS settings it needs.
enum Wrap {
    Implicit(TlsParameters),
    StartTls(TlsParameters),
    Plain,
}

/// Sends plain-text mails through one SMTP server, one connection per mail.
pub struct EmailSender {
    host: String,
    port: u16,
    wrap: Wrap,
    login: Option<SmtpLogin>,
    from: Mailbox,
    hello: ClientId,
}

impl EmailSender {
    /// A sender through the server `settings` names.
    ///
    /// # Errors
    /// [`NotifyError::Sender`] when the sender is not a mailbox, and [`NotifyError::Tls`] when
    /// the TLS settings for the host cannot be set up.
    pub fn new(settings: SmtpSettings) -> Result<Self, NotifyError> {
        install_crypto_provider();
        let from: Mailbox = settings.from.parse().map_err(|_| NotifyError::Sender)?;
        let tls = || {
            TlsParameters::builder(settings.host.clone())
                .build_rustls()
                .map_err(|_| NotifyError::Tls)
        };
        let wrap = match settings.security {
            SmtpSecurity::Tls => Wrap::Implicit(tls()?),
            SmtpSecurity::StartTls => Wrap::StartTls(tls()?),
            SmtpSecurity::None => Wrap::Plain,
        };
        let hello = ClientId::Domain(from.email.domain().to_owned());
        Ok(Self {
            host: settings.host,
            port: settings.port,
            wrap,
            login: settings.login,
            from,
            hello,
        })
    }

    /// Mails `body` to `to`, under one line of `subject`.
    async fn mail(&self, to: &str, subject: &str, body: String) -> Result<(), SendFailure> {
        let to: Mailbox = to.parse().map_err(|_| permanent(FailureReason::Refused))?;
        let mail = Message::builder()
            .from(self.from.clone())
            .to(to)
            .subject(one_line(subject))
            .header(ContentType::TEXT_PLAIN)
            .body(body)
            .map_err(|_| permanent(FailureReason::Refused))?;
        let data = mail.formatted();
        let until = Instant::now() + TOTAL_TIMEOUT;
        let mut connection = timeout_at(until, self.announce(mail.envelope()))
            .await
            .unwrap_or(Err(transient(FailureReason::Timeout)))?;
        let Ok(answer) = timeout_at(until, connection.message(&data)).await else {
            return Err(transient(FailureReason::Unanswered));
        };
        leave(connection).await;
        answer.map(drop).map_err(failed_at(Step::Answer))
    }

    /// Opens a connection, protected as configured, and logs in when an account is set.
    async fn connect(&self) -> Result<AsyncSmtpConnection, SendFailure> {
        let implicit = match &self.wrap {
            Wrap::Implicit(tls) => Some(tls.clone()),
            Wrap::StartTls(_) | Wrap::Plain => None,
        };
        let mut connection = AsyncSmtpConnection::connect_tokio1(
            (self.host.as_str(), self.port),
            Some(CONNECT_TIMEOUT),
            &self.hello,
            implicit,
            None,
        )
        .await
        .map_err(failed_at(Step::Connect))?;
        let opened = async {
            if let Wrap::StartTls(tls) = &self.wrap {
                connection
                    .starttls(tls.clone(), &self.hello)
                    .await
                    .map_err(failed_at(Step::Connect))?;
            }
            if let Some(login) = &self.login {
                let credentials =
                    Credentials::new(login.user.clone(), login.password.expose().to_owned());
                connection
                    .auth(&[Mechanism::Plain, Mechanism::Login], &credentials)
                    .await
                    .map_err(failed_at(Step::Login))?;
            }
            Ok(())
        }
        .await;
        match opened {
            Ok(()) => Ok(connection),
            Err(failure) => {
                leave(connection).await;
                Err(failure)
            }
        }
    }

    /// Tells the mail server over a new connection, command by command, from whom and to whom a mail goes.
    /// The connection, once the mail server waits for the mail itself.
    async fn announce(&self, envelope: &Envelope) -> Result<AsyncSmtpConnection, SendFailure> {
        let mut connection = self.connect().await?;
        let announced = async {
            connection
                .command(Mail::new(envelope.from().cloned(), Vec::new()))
                .await
                .map_err(failed_at(Step::Sender))?;
            for recipient in envelope.to() {
                connection
                    .command(Rcpt::new(recipient.clone(), Vec::new()))
                    .await
                    .map_err(failed_at(Step::Recipient))?;
            }
            connection
                .command(Data)
                .await
                .map_err(failed_at(Step::Content))?;
            Ok(())
        }
        .await;
        match announced {
            Ok(()) => Ok(connection),
            Err(failure) => {
                leave(connection).await;
                Err(failure)
            }
        }
    }
}

/// Ends a connection. What the mail server said of the mail stands, however it parts.
async fn leave(mut connection: AsyncSmtpConnection) {
    let _ = timeout(GOODBYE, connection.abort()).await;
}

impl fmt::Debug for EmailSender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EmailSender")
    }
}

#[async_trait]
impl ChannelSender for EmailSender {
    fn kind(&self) -> ChannelKind {
        ChannelKind::Email
    }

    async fn send(&self, to: &ChannelAddress, what: &Outgoing) -> Result<(), SendFailure> {
        let (subject, body) = match what {
            Outgoing::Notice { text, base } => (text.title.as_str(), notice_body(text, base)),
            Outgoing::Plain(text) => (PLAIN_SUBJECT, text.clone()),
        };
        self.mail(to.as_str(), subject, body).await
    }
}

#[async_trait]
impl Mailer for EmailSender {
    async fn send(&self, letter: &Letter) -> Result<(), SendFailure> {
        let body = letter.body.clone();
        self.mail(letter.to.as_str(), &letter.subject, body).await
    }
}

/// The part of the exchange a reply answered.
#[derive(Clone, Copy)]
enum Step {
    Connect,
    Login,
    Sender,
    Recipient,
    Content,
    /// The mail server has the content, and says whether it takes the mail.
    Answer,
}

/// The failure an error of the mail client is at `step`. The error itself is dropped here, as its
/// text may quote the server.
fn failed_at(step: Step) -> impl Fn(SmtpError) -> SendFailure {
    move |error| match error.status() {
        Some(code) => reply_failure(step, u16::from(code)),
        None if matches!(step, Step::Answer) => transient(FailureReason::Unanswered),
        None if error.is_timeout() => transient(FailureReason::Timeout),
        None if error.is_client() => permanent(FailureReason::Refused),
        None => transient(FailureReason::Refused),
    }
}

/// What a negative reply of `code` at `step` means for the send: an unknown recipient breaks the
/// channel, a refused login concerns the operator, any other 4xx may pass, any other 5xx is final.
fn reply_failure(step: Step, code: u16) -> SendFailure {
    match (step, code) {
        (Step::Recipient, 550 | 551 | 553) => address_gone(),
        (Step::Login, 535) => permanent(FailureReason::Credentials),
        (_, 400..=499) => transient(FailureReason::Smtp4xx),
        _ => permanent(FailureReason::Smtp5xx),
    }
}

/// `text` with every line break turned into a space, so it stays one header line.
fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

/// The plain body of a notice: the title, then per thing that waits its headline and subject and,
/// on the next line, its full link, then the count of the rest.
fn notice_body(text: &NoticeText, base: &PublicUrl) -> String {
    let mut out = one_line(&text.title);
    out.push('\n');
    for line in &text.lines {
        out.push_str(&format!(
            "\n- {}: {}\n  {}\n",
            line.headline,
            line.subject,
            base.join(&line.path)
        ));
    }
    if let Some(more) = text.more_line() {
        out.push('\n');
        out.push_str(&more);
        out.push('\n');
    }
    out
}
