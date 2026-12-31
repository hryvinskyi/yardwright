//! A member's browser, as far as the pages' own scripts and forms use it: signed in through the
//! sign-in form, it keeps the session's cookie and sends the form's token with every change.

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::{Value, json};

use yw_server::ui::{ENTER_COOKIE, FORM_TOKEN_HEADER, JOIN_COOKIE, LOGIN_COOKIE, SESSION_COOKIE};

use crate::{Person, Setup, SetupError, TestServer, failed};

/// How long an answer is waited for.
const PATIENCE: Duration = Duration::from_secs(20);

/// A browser signed in as one member.
pub struct Browser {
    address: SocketAddr,
    cookie: String,
    form_token: String,
}

/// What the link of a sign-in ticket came to.
#[derive(Debug, PartialEq, Eq)]
pub struct Entered {
    /// Whom it signed in.
    pub handle: String,
    /// The path of the page it led to.
    pub page: String,
}

/// What the server answered.
struct Answer {
    status: u16,
    head: String,
    body: String,
}

/// What a request carries besides its path.
#[derive(Default)]
struct Sent<'a> {
    cookie: Option<&'a str>,
    form_token: Option<&'a str>,
    /// The body and its content type.
    body: Option<(&'a str, Vec<u8>)>,
}

impl TestServer {
    /// Signs `who` in as the sign-in page does.
    ///
    /// # Errors
    /// When the server does not let them in.
    pub fn browser(&self, who: &Person) -> Setup<Browser> {
        let address = self.address;
        let shown = request(address, "GET", "/ui/login", &Sent::default())?;
        let nonce = shown.set_cookie(LOGIN_COOKIE)?;
        let cookie = format!("{LOGIN_COOKIE}={nonce}");
        let form = form(&[("csrf", &nonce), ("token", &who.token)]);
        let sent = Sent {
            cookie: Some(&cookie),
            body: Some(form),
            ..Sent::default()
        };
        let secret = request(address, "POST", "/ui/login", &sent)?.set_cookie(SESSION_COOKIE)?;
        let cookie = format!("{SESSION_COOKIE}={secret}");
        let sent = Sent {
            cookie: Some(&cookie),
            ..Sent::default()
        };
        let form_token = request(address, "GET", "/ui/", &sent)?.form_token()?;
        Ok(Browser {
            address,
            cookie,
            form_token,
        })
    }

    /// Opens the link of an invitation and joins by it as `handle`, as its page does.
    ///
    /// # Errors
    /// When the link leads to no such page, or the server lets nobody join by it.
    pub fn join(&self, link: &str, handle: &str) -> Setup<Person> {
        let (page, _, secret) = self.opened(link, JOIN_COOKIE)?;
        // The same key again would be the same person joining once more.
        let key = format!("yw_{handle:k<43}");
        let joined = page.change(
            "/ui/api/join",
            &json!({"secret": secret, "handle": handle, "display_name": handle, "key": key}),
        )?;
        let token = joined["token"].as_str().unwrap_or_default();
        self.sign_in(handle, token)
    }

    /// Opens the link of a sign-in ticket, says yes to it and goes where it leads, as its page does.
    ///
    /// # Errors
    /// When the link leads to no such page, signs nobody in, or leads to no page of whom it signs in.
    pub fn enter(&self, link: &str) -> Setup<Entered> {
        let (page, shown, ticket) = self.opened(link, ENTER_COOKIE)?;
        let named = page.change("/ui/api/enter/look", &json!({"ticket": ticket}))?;
        let [who] = named["members"].as_array().map_or(&[][..], Vec::as_slice) else {
            return Err(SetupError(format!(
                "{link} signs in not one member: {named}"
            )));
        };
        let body = json!({
            "ticket": ticket, "member": who["member"], "project": who["project"]["slug"],
            "signs_out": null,
        })
        .to_string();
        let body = ("application/json", body.into_bytes());
        let answer = page.send("POST", "/ui/api/enter", Some(body))?;
        accepted(&answer)?;
        let session = answer.set_cookie(SESSION_COOKIE)?;
        let next = shown.between("data-next=\"", "where the page leads")?;
        let sent = Sent {
            cookie: Some(&format!("{SESSION_COOKIE}={session}")),
            ..Sent::default()
        };
        let landed = request(self.address, "GET", &next, &sent)?;
        if landed.status != 200 {
            return Err(SetupError(format!("{next} answers {}", landed.status)));
        }
        Ok(Entered {
            handle: who["handle"].as_str().unwrap_or_default().to_owned(),
            page: next,
        })
    }

    /// The page that `link` leads to, opened by a browser that keeps its cookie of this name, what the
    /// server answered, and the secret of the link.
    fn opened<'a>(&self, link: &'a str, cookie: &str) -> Setup<(Browser, Answer, &'a str)> {
        let (page, secret) = link
            .split_once('#')
            .ok_or_else(|| SetupError(format!("{link} carries no secret")))?;
        let path = page
            .strip_prefix(&self.url())
            .ok_or_else(|| SetupError(format!("{page} is not on this server")))?;
        let shown = request(self.address, "GET", path, &Sent::default())?;
        accepted(&shown)?;
        let form_token = shown.set_cookie(cookie)?;
        let browser = Browser {
            address: self.address,
            cookie: format!("{cookie}={form_token}"),
            form_token,
        };
        Ok((browser, shown, secret))
    }
}

impl Browser {
    /// Reads `path` of the pages' own API.
    ///
    /// # Errors
    /// When the server refuses or its answer is not JSON.
    pub fn read(&self, path: &str) -> Setup<Value> {
        self.done(self.send("GET", path, None)?)
    }

    /// Sends `body` to `path` of the pages' own API, and answers what the server did with it.
    ///
    /// # Errors
    /// When the server refuses or its answer is not JSON.
    pub fn change(&self, path: &str, body: &Value) -> Setup<Value> {
        let body = ("application/json", body.to_string().into_bytes());
        self.done(self.send("POST", path, Some(body))?)
    }

    /// Puts `body` at `path` of the pages' own API, and answers what the server did with it.
    ///
    /// # Errors
    /// When the server refuses or its answer is not JSON.
    pub fn put(&self, path: &str, body: &Value) -> Setup<Value> {
        let body = ("application/json", body.to_string().into_bytes());
        self.done(self.send("PUT", path, Some(body))?)
    }

    /// Puts a file that holds `content` at `path` of the pages' own API, and answers what the server
    /// did with it.
    ///
    /// # Errors
    /// When the server refuses or its answer is not JSON.
    pub fn put_file(&self, path: &str, content: &[u8]) -> Setup<Value> {
        let body = ("application/octet-stream", content.to_vec());
        self.done(self.send("PUT", path, Some(body))?)
    }

    /// Takes away what is at `path` of the pages' own API.
    ///
    /// # Errors
    /// When the server refuses.
    pub fn take_away(&self, path: &str) -> Setup<()> {
        accepted(&self.send("DELETE", path, None)?)
    }

    /// Submits the form at `path` with these fields.
    ///
    /// # Errors
    /// When the server refuses.
    pub fn submit(&self, path: &str, fields: &[(&str, &str)]) -> Setup<()> {
        let token = ("csrf", self.form_token.as_str());
        let fields: Vec<_> = std::iter::once(token)
            .chain(fields.iter().copied())
            .collect();
        let answer = self.send("POST", path, Some(form(&fields)))?;
        accepted(&answer)
    }

    fn send(&self, method: &str, path: &str, body: Option<(&str, Vec<u8>)>) -> Setup<Answer> {
        let sent = Sent {
            cookie: Some(&self.cookie),
            form_token: Some(&self.form_token),
            body,
        };
        request(self.address, method, path, &sent)
    }

    fn done(&self, answer: Answer) -> Setup<Value> {
        accepted(&answer)?;
        serde_json::from_str(&answer.body).map_err(failed("the answer is JSON"))
    }
}

impl Answer {
    fn set_cookie(&self, name: &str) -> Setup<String> {
        self.head
            .lines()
            .filter_map(|line| line.split_once(": "))
            .filter(|(header, _)| header.eq_ignore_ascii_case("set-cookie"))
            .filter_map(|(_, cookie)| cookie.split(';').next()?.split_once('='))
            .find(|(cookie, _)| *cookie == name)
            .map(|(_, value)| value.to_owned())
            .ok_or_else(|| self.lacks(name))
    }

    fn form_token(&self) -> Setup<String> {
        self.between(r#"name="csrf" value=""#, "the form token")
    }

    /// The value of the attribute that follows `before`, which is `what`.
    fn between(&self, before: &str, what: &str) -> Setup<String> {
        self.body
            .split_once(before)
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(value, _)| value.to_owned())
            .ok_or_else(|| self.lacks(what))
    }

    fn lacks(&self, what: &str) -> SetupError {
        SetupError(format!("no {what} in the answer {}", self.status))
    }
}

fn accepted(answer: &Answer) -> Setup<()> {
    if (200..400).contains(&answer.status) {
        Ok(())
    } else {
        Err(SetupError(format!("{}: {}", answer.status, answer.body)))
    }
}

/// The fields as a form sends them, with its content type.
fn form(fields: &[(&str, &str)]) -> (&'static str, Vec<u8>) {
    let escaped = |text: &str| -> String {
        text.bytes()
            .map(|byte| match byte {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                    char::from(byte).to_string()
                }
                other => format!("%{other:02X}"),
            })
            .collect()
    };
    let pairs: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("{}={}", escaped(name), escaped(value)))
        .collect();
    (
        "application/x-www-form-urlencoded",
        pairs.join("&").into_bytes(),
    )
}

fn request(address: SocketAddr, method: &str, path: &str, sent: &Sent<'_>) -> Setup<Answer> {
    let mut text = format!("{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n");
    if let Some(cookie) = sent.cookie {
        text.push_str(&format!("Cookie: {cookie}\r\n"));
    }
    if let Some(token) = sent.form_token {
        text.push_str(&format!("{FORM_TOKEN_HEADER}: {token}\r\n"));
    }
    let body = match &sent.body {
        Some((kind, body)) => {
            text.push_str(&format!("Content-Type: {kind}\r\n"));
            body.as_slice()
        }
        None => &[],
    };
    text.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));

    let mut stream = TcpStream::connect(address).map_err(failed("the server is reached"))?;
    stream
        .set_read_timeout(Some(PATIENCE))
        .map_err(failed("a time limit"))?;
    stream
        .write_all(&[text.as_bytes(), body].concat())
        .map_err(failed("the request is sent"))?;
    let mut answer = Vec::new();
    stream
        .read_to_end(&mut answer)
        .map_err(failed("the answer is read"))?;
    let answer = String::from_utf8(answer).map_err(failed("the answer is text"))?;
    let (head, body) = answer
        .split_once("\r\n\r\n")
        .ok_or_else(|| SetupError("the answer has no end of its headers".to_owned()))?;
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .ok_or_else(|| SetupError("the answer has no status".to_owned()))?;
    Ok(Answer {
        status,
        head: head.to_owned(),
        body: body.to_owned(),
    })
}
