//! A minimal SMTP endpoint that records each mail and can refuse one command.

use std::io::{self, BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use crate::lock;

/// A command the endpoint can be told to refuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpCommand {
    /// `AUTH`, in either of the mechanisms it offers; refused at its last step.
    Auth,
    /// `MAIL FROM`.
    Mail,
    /// `RCPT TO`.
    Rcpt,
    /// `DATA`.
    Data,
}

/// One mail the endpoint accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mail {
    /// The envelope's sender, as `MAIL FROM` named it, without the angle brackets.
    pub from: String,
    /// The envelope's recipients, as each `RCPT TO` named it, without the angle brackets.
    pub to: Vec<String>,
    /// The message as it arrived after `DATA`, its lines joined by CRLF, with dot-stuffing undone.
    pub data: String,
}

/// What the endpoint does other than to take every mail and answer every command.
#[derive(Clone)]
enum Manner {
    /// It refuses this command with this reply line.
    Refuses {
        /// The command.
        command: SmtpCommand,
        /// The reply line.
        reply: String,
    },
    /// It says that it took a mail, and answers nothing after that.
    FallsSilent,
    /// It takes a mail and closes the connection without saying so.
    HangsUp,
}

/// An SMTP endpoint on an ephemeral port of the loopback address: it greets, answers `EHLO`
/// without offering `STARTTLS`, accepts `AUTH PLAIN` and `AUTH LOGIN` with any credentials, and
/// takes `MAIL`, `RCPT`, `DATA`, `RSET`, `NOOP` and `QUIT`. It may be told to refuse one command
/// with a reply of the test's choosing, or to answer no more once it has a mail.
pub struct FakeSmtp {
    address: SocketAddr,
    mails: Arc<Mutex<Vec<Mail>>>,
}

impl FakeSmtp {
    /// An endpoint that accepts every mail.
    ///
    /// # Errors
    /// When no port can be bound.
    pub fn start() -> io::Result<Self> {
        Self::serve(None)
    }

    /// An endpoint that answers `reply`, a whole reply line such as `550 5.1.1 no such user`,
    /// to every `command`, and accepts everything else.
    ///
    /// # Errors
    /// When no port can be bound.
    pub fn refusing(command: SmtpCommand, reply: &str) -> io::Result<Self> {
        Self::serve(Some(Manner::Refuses {
            command,
            reply: reply.to_owned(),
        }))
    }

    /// An endpoint that says that it took a mail and answers nothing after that, on a connection that it
    /// keeps open.
    ///
    /// # Errors
    /// When no port can be bound.
    pub fn falling_silent() -> io::Result<Self> {
        Self::serve(Some(Manner::FallsSilent))
    }

    /// An endpoint that takes a mail and closes the connection without saying so.
    ///
    /// # Errors
    /// When no port can be bound.
    pub fn hanging_up() -> io::Result<Self> {
        Self::serve(Some(Manner::HangsUp))
    }

    fn serve(manner: Option<Manner>) -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let mails = Arc::new(Mutex::new(Vec::new()));
        let serving = Arc::clone(&mails);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let mails = Arc::clone(&serving);
                let manner = manner.clone();
                std::thread::spawn(move || {
                    let _ = session(stream, manner.as_ref(), &mails);
                });
            }
        });
        Ok(Self { address, mails })
    }

    /// Its host, `127.0.0.1`.
    pub fn host(&self) -> String {
        self.address.ip().to_string()
    }

    /// Its port.
    pub fn port(&self) -> u16 {
        self.address.port()
    }

    /// Every mail accepted so far, in the order they arrived.
    pub fn mails(&self) -> Vec<Mail> {
        lock(&self.mails).clone()
    }
}

/// The envelope of the mail being sent on one connection.
#[derive(Default)]
struct Envelope {
    from: String,
    to: Vec<String>,
}

/// Serves one connection until the client quits or closes it.
fn session(stream: TcpStream, manner: Option<&Manner>, mails: &Mutex<Vec<Mail>>) -> io::Result<()> {
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let refused = |asked: SmtpCommand| match manner {
        Some(Manner::Refuses { command, reply }) if *command == asked => Some(reply.clone()),
        Some(Manner::Refuses { .. } | Manner::FallsSilent | Manner::HangsUp) | None => None,
    };
    reply(&mut writer, "220 fake ESMTP ready")?;
    let mut envelope = Envelope::default();
    loop {
        let Some(line) = read_line(&mut reader)? else {
            return Ok(());
        };
        let upper = line.to_ascii_uppercase();
        if upper.starts_with("EHLO") || upper.starts_with("HELO") {
            reply(
                &mut writer,
                "250-fake greets you\r\n250-AUTH PLAIN LOGIN\r\n250 8BITMIME",
            )?;
        } else if upper.starts_with("AUTH LOGIN") {
            reply(&mut writer, "334 VXNlcm5hbWU6")?;
            read_line(&mut reader)?;
            reply(&mut writer, "334 UGFzc3dvcmQ6")?;
            read_line(&mut reader)?;
            let answer = refused(SmtpCommand::Auth);
            reply(
                &mut writer,
                answer.as_deref().unwrap_or("235 2.7.0 accepted"),
            )?;
        } else if upper.starts_with("AUTH PLAIN") {
            if upper.trim_end() == "AUTH PLAIN" {
                reply(&mut writer, "334 ")?;
                read_line(&mut reader)?;
            }
            let answer = refused(SmtpCommand::Auth);
            reply(
                &mut writer,
                answer.as_deref().unwrap_or("235 2.7.0 accepted"),
            )?;
        } else if upper.starts_with("MAIL FROM:") {
            match refused(SmtpCommand::Mail) {
                Some(answer) => reply(&mut writer, &answer)?,
                None => {
                    envelope = Envelope {
                        from: path_of(&line),
                        to: Vec::new(),
                    };
                    reply(&mut writer, "250 2.1.0 ok")?;
                }
            }
        } else if upper.starts_with("RCPT TO:") {
            match refused(SmtpCommand::Rcpt) {
                Some(answer) => reply(&mut writer, &answer)?,
                None => {
                    envelope.to.push(path_of(&line));
                    reply(&mut writer, "250 2.1.5 ok")?;
                }
            }
        } else if upper == "DATA" {
            if let Some(answer) = refused(SmtpCommand::Data) {
                reply(&mut writer, &answer)?;
                continue;
            }
            reply(&mut writer, "354 end with <CRLF>.<CRLF>")?;
            let data = read_data(&mut reader)?;
            let taken = std::mem::take(&mut envelope);
            lock(mails).push(Mail {
                from: taken.from,
                to: taken.to,
                data,
            });
            if matches!(manner, Some(Manner::HangsUp)) {
                return Ok(());
            }
            reply(&mut writer, "250 2.0.0 queued")?;
            if matches!(manner, Some(Manner::FallsSilent)) {
                while read_line(&mut reader)?.is_some() {}
                return Ok(());
            }
        } else if upper == "RSET" {
            envelope = Envelope::default();
            reply(&mut writer, "250 2.0.0 reset")?;
        } else if upper == "NOOP" {
            reply(&mut writer, "250 2.0.0 ok")?;
        } else if upper == "QUIT" {
            reply(&mut writer, "221 2.0.0 bye")?;
            return Ok(());
        } else {
            reply(&mut writer, "500 5.5.1 unknown command")?;
        }
    }
}

/// Writes `text` and a line break.
fn reply(writer: &mut impl Write, text: &str) -> io::Result<()> {
    writer.write_all(text.as_bytes())?;
    writer.write_all(b"\r\n")?;
    writer.flush()
}

/// The next line without its line break; `None` when the connection closed.
fn read_line(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    Ok(Some(line.trim_end_matches(['\r', '\n']).to_owned()))
}

/// The lines of a message up to the lone `.`, joined by CRLF, with a leading dot of each line
/// removed as the client doubled it.
fn read_data(reader: &mut impl BufRead) -> io::Result<String> {
    let mut lines = Vec::new();
    while let Some(line) = read_line(reader)? {
        if line == "." {
            break;
        }
        lines.push(line.strip_prefix('.').map_or(line.clone(), str::to_owned));
    }
    Ok(lines.join("\r\n"))
}

/// The address between the angle brackets of a `MAIL FROM` or `RCPT TO` line.
fn path_of(line: &str) -> String {
    let start = line.find('<').map_or(0, |at| at + 1);
    let end = line.rfind('>').unwrap_or(line.len());
    line.get(start..end).unwrap_or_default().to_owned()
}
