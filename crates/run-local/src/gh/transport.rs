//! A request to GitHub through its command line tool: how it is sent, read, and tried again.

use std::io;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use yw_run::ForgeError;

use super::{GhForge, HOST};
use crate::supervise::{CaptureError, NEVER, capture};

const TIME: Duration = Duration::from_secs(120);
const MAX_READ_ATTEMPTS: u32 = 3;
const POLL: Duration = Duration::from_millis(25);

impl GhForge {
    pub(super) fn budget(&self) -> Budget<'_> {
        let limit = Instant::now() + TIME;
        Budget {
            deadline: self.deadline.map_or(limit, |deadline| deadline.min(limit)),
            stop: self.stop.as_deref().unwrap_or(&NEVER),
        }
    }

    fn not_run(&self, source: io::Error) -> ForgeError {
        ForgeError::NotRun {
            program: "gh".to_owned(),
            source,
        }
    }

    pub(super) fn refused(&self, said: impl Into<String>) -> ForgeError {
        ForgeError::Refused {
            program: "gh".to_owned(),
            said: said.into(),
        }
    }

    pub(super) fn unreadable(&self, reason: &str) -> ForgeError {
        ForgeError::Unreadable {
            program: "gh".to_owned(),
            answer: reason.to_owned(),
        }
    }

    pub(super) fn answer(
        &self,
        budget: Budget<'_>,
        method: &str,
        endpoint: &str,
        fields: &[String],
        json: Option<&[u8]>,
    ) -> Result<Output, ForgeError> {
        let mut command = self.request(method, endpoint);
        for field in fields {
            command.args(["--raw-field", field]);
        }
        if json.is_some() {
            command.args(["--input", "-"]);
        }
        self.sent(command, budget, method, json)
    }

    pub(super) fn request(&self, method: &str, endpoint: &str) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args([
                "api",
                "--method",
                method,
                "--hostname",
                HOST,
                "--include",
                endpoint,
            ])
            .current_dir(&self.checkout)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("NO_COLOR", "1")
            .env_remove("GH_DEBUG")
            .env_remove("GH_FORCE_TTY");
        command
    }

    pub(super) fn sent(
        &self,
        command: Command,
        budget: Budget<'_>,
        method: &str,
        json: Option<&[u8]>,
    ) -> Result<Output, ForgeError> {
        let output = capture(command, json, budget.deadline, budget.stop).map_err(|failure| {
            let error = match failure.error {
                CaptureError::Io(error) => self.not_run(error),
                CaptureError::OutOfTime => ForgeError::OutOfTime("gh".to_owned()),
                CaptureError::Stopped => self.refused("forge request stopped"),
                CaptureError::TooLarge => self.unreadable("response exceeded its size limit"),
            };
            if method == "POST" && !failure.started {
                ForgeError::NotDispatched(Box::new(error))
            } else {
                error
            }
        })?;
        Ok(Output {
            success: output.status.success(),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }

    pub(super) fn get<T: serde::de::DeserializeOwned>(
        &self,
        budget: Budget<'_>,
        endpoint: &str,
    ) -> Result<(T, bool), ForgeError> {
        self.get_known(budget, endpoint)?
            .ok_or_else(|| self.no_access(404))
    }

    /// Reads as [`Self::get`] does; none where GitHub answers that there is no such thing.
    pub(super) fn get_known<T: serde::de::DeserializeOwned>(
        &self,
        budget: Budget<'_>,
        endpoint: &str,
    ) -> Result<Option<(T, bool)>, ForgeError> {
        for attempt in 1..=MAX_READ_ATTEMPTS {
            let output = self.answer(budget, "GET", endpoint, &[], None)?;
            let response = Response::parse(&output.stdout);
            if output.success
                && let Some(reply) = response.as_ref().filter(|r| r.status == 200)
            {
                return Ok(Some((self.decode(reply)?, reply.has_next())));
            }
            if response.as_ref().is_some_and(|reply| reply.status == 404) {
                return Ok(None);
            }
            if let Some(delay) = output.retry_delay(response.as_ref(), attempt) {
                if attempt == MAX_READ_ATTEMPTS || delay >= budget.remaining()? {
                    return Err(ForgeError::RetryAfter {
                        status: response.as_ref().map(|reply| reply.status),
                        seconds: whole_seconds(delay),
                    });
                }
                budget.wait(delay)?;
            } else {
                return Err(self.failed(response.as_ref()));
            }
        }
        Err(self.refused("temporary GitHub failure, please retry the read"))
    }

    pub(super) fn no_access(&self, status: u16) -> ForgeError {
        self.refused(format!(
            "GitHub returned HTTP {status}. Check gh authentication and repository access"
        ))
    }

    pub(super) fn failed(&self, response: Option<&Response<'_>>) -> ForgeError {
        match response {
            Some(r) if matches!(r.status, 401 | 403 | 404) => self.no_access(r.status),
            Some(r) if r.status >= 300 => {
                self.refused(format!("GitHub returned HTTP {}", r.status))
            }
            Some(_) => self.unreadable("unexpected GitHub response"),
            None => self.refused(
                "GitHub sent no readable HTTP status. Check gh authentication and connectivity",
            ),
        }
    }

    pub(super) fn decode<T: serde::de::DeserializeOwned>(
        &self,
        response: &Response<'_>,
    ) -> Result<T, ForgeError> {
        serde_json::from_slice(response.body)
            .map_err(|_| self.unreadable("invalid GitHub response JSON"))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Budget<'a> {
    deadline: Instant,
    stop: &'a AtomicBool,
}

impl Budget<'_> {
    fn remaining(self) -> Result<Duration, ForgeError> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(ForgeError::Refused {
                program: "gh".to_owned(),
                said: "forge request stopped".to_owned(),
            });
        }
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|time| !time.is_zero())
            .ok_or_else(|| ForgeError::OutOfTime("gh".to_owned()))
    }

    fn wait(self, delay: Duration) -> Result<(), ForgeError> {
        let until = Instant::now() + delay;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            std::thread::sleep(left.min(POLL).min(self.remaining()?));
        }
        Ok(())
    }
}

pub(super) fn whole_seconds(duration: Duration) -> u64 {
    duration
        .as_secs()
        .saturating_add(u64::from(duration.subsec_nanos() != 0))
}

pub(super) struct Output {
    pub(super) success: bool,
    pub(super) stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl Output {
    fn retry_delay(&self, response: Option<&Response<'_>>, attempt: u32) -> Option<Duration> {
        if let Some(response) = response {
            return response.retry_delay(attempt, SystemTime::now());
        }
        let stderr = String::from_utf8_lossy(&self.stderr);
        let temporary = [
            "connection reset by peer",
            "i/o timeout",
            "unexpected EOF",
            "TLS handshake timeout",
        ];
        (!self.success && temporary.iter().any(|message| stderr.contains(message)))
            .then(|| backoff(attempt))
    }
}

pub(super) struct Response<'a> {
    pub(super) status: u16,
    headers: &'a str,
    pub(super) body: &'a [u8],
}

impl<'a> Response<'a> {
    pub(super) fn parse(bytes: &'a [u8]) -> Option<Self> {
        let mut lines = bytes.split_inclusive(|&byte| byte == b'\n');
        let status_line = std::str::from_utf8(lines.next()?).ok()?;
        let mut status_parts = status_line.split_whitespace();
        if !status_parts.next()?.starts_with("HTTP/") {
            return None;
        }
        let status = status_parts.next()?.parse().ok()?;
        let mut headers_end = status_line.len();
        for line in lines {
            if matches!(line, b"\r\n" | b"\n") {
                return Some(Self {
                    status,
                    headers: std::str::from_utf8(&bytes[status_line.len()..headers_end]).ok()?,
                    body: &bytes[headers_end + line.len()..],
                });
            }
            headers_end += line.len();
        }
        None
    }

    fn header(&self, key: &str) -> Option<&str> {
        self.headers.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case(key).then(|| value.trim())
        })
    }

    fn has_next(&self) -> bool {
        self.header("link").is_some_and(|link| {
            link.split(',').any(|entry| {
                entry
                    .split(';')
                    .skip(1)
                    .any(|parameter| parameter.trim() == "rel=\"next\"")
            })
        })
    }

    pub(super) fn retry_delay(&self, attempt: u32, now: SystemTime) -> Option<Duration> {
        let retry_after = self.header("retry-after").and_then(|value| {
            value
                .parse::<u64>()
                .ok()
                .map(Duration::from_secs)
                .or_else(|| {
                    let retry = httpdate::parse_http_date(value).ok()?;
                    Some(retry.duration_since(now).unwrap_or_default())
                })
        });
        let exhausted = self.header("x-ratelimit-remaining") == Some("0");
        let reset = self.header("x-ratelimit-reset").and_then(|value| {
            let epoch = value.parse::<u64>().ok()?;
            let reset = UNIX_EPOCH.checked_add(Duration::from_secs(epoch))?;
            Some(reset.duration_since(now).unwrap_or_default())
        });
        let rate_limited = self.status == 429
            || (self.status == 403 && (exhausted || retry_after.is_some() || self.rate_message()));
        if rate_limited {
            let reset = if exhausted { reset } else { None };
            return Some(match retry_after.max(reset) {
                Some(delay) => delay.max(backoff(attempt)),
                None => Duration::from_secs(60) * (1 << (attempt - 1)),
            });
        }
        matches!(self.status, 408 | 500 | 502..=504)
            .then(|| retry_after.unwrap_or_default().max(backoff(attempt)))
    }

    fn rate_message(&self) -> bool {
        #[derive(Deserialize)]
        struct ErrorMessage {
            message: String,
        }
        serde_json::from_slice::<ErrorMessage>(self.body)
            .is_ok_and(|error| error.message.to_ascii_lowercase().contains("rate limit"))
    }
}

fn backoff(attempt: u32) -> Duration {
    Duration::from_secs(1 << (attempt - 1))
}

pub(super) fn query_value(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    const HEX: &[u8] = b"0123456789ABCDEF";
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}
