//! The page a person comes back to once they signed in or sent a form. Its address comes from the
//! request, so it is followed only as an address of this service's own pages: a link made by
//! somebody else can lead a person who signs in nowhere but there.

use axum::http::Method;
use axum::http::request::Parts;

use crate::percent::query_value;

/// The page to sign in at.
const SIGN_IN: &str = "/ui/login";

/// The page that signs in with a ticket sent by mail.
const MAILED: &str = "/ui/enter?by=mail";

/// Where the pages are, and the address of the first of them.
const PAGES: &str = "/ui/";

/// How long an address may be. Encoded into the address of the sign-in page it takes up to three
/// times as much, which still fits in the 8 KiB that proxies allow for the first line of a request.
const MAX_BYTES: usize = 2000;

/// An address under the pages of this service, with its query and the part after `#`, which a
/// browser follows to no other place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnTo(String);

impl ReturnTo {
    /// The address, when a browser that follows it stays under the pages: it begins with their
    /// path, holds only visible ASCII, and its path has no `\`, which browsers read as `/`, and no
    /// segment that leads up. The sign-in page itself is no page to come back to.
    pub fn parse(address: &str) -> Option<Self> {
        let path = address.split(['?', '#']).next().unwrap_or_default();
        let stays = address.len() <= MAX_BYTES
            && address.bytes().all(|byte| byte.is_ascii_graphic())
            && path.starts_with(PAGES)
            && path != SIGN_IN
            && !path.contains('\\')
            && !path.split('/').any(is_dots);
        stays.then(|| Self(address.to_owned()))
    }

    /// The page a request asked for. None for the first page, where a sign-in leads by itself, and
    /// for a request that sends something: its address answers nobody who opens it.
    pub fn of_request(parts: &Parts) -> Option<Self> {
        let asked = parts.uri.path_and_query()?.as_str();
        (matches!(parts.method, Method::GET | Method::HEAD) && asked != PAGES)
            .then(|| Self::parse(asked))
            .flatten()
    }

    /// The address.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether browsers read a segment of a path as the directory itself or the one above it, which
/// they do for an encoded dot too.
fn is_dots(segment: &str) -> bool {
    let read = segment.to_ascii_lowercase().replace("%2e", ".");
    matches!(read.as_str(), "." | "..")
}

/// The address to sign in at, from where a person comes back to the page named.
pub fn sign_in_address(back: Option<&ReturnTo>) -> String {
    back.map_or_else(
        || SIGN_IN.to_owned(),
        |page| format!("{SIGN_IN}?next={}", query_value(page.as_str())),
    )
}

/// The address of the page that signs in with a ticket sent by mail and leads to the page named.
pub fn mailed_address(next: Option<&str>) -> String {
    next.and_then(ReturnTo::parse).map_or_else(
        || MAILED.to_owned(),
        |page| format!("{MAILED}&next={}", query_value(page.as_str())),
    )
}

/// Where a sign-in leads: the page named, or the first one.
pub fn signed_in_address(next: Option<&str>) -> String {
    next.and_then(ReturnTo::parse)
        .map_or_else(|| PAGES.to_owned(), |ReturnTo(page)| page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_of_this_service_is_come_back_to_with_its_query_and_fragment() {
        let longest = format!("/ui/search?q={}", "a".repeat(MAX_BYTES - 13));
        for page in [
            "/ui/search?q=../a",
            "/ui/search?q=%D0%B9",
            "/ui/kanban/items/7/runs/r-1/changes/src%2Ffees.rs",
            "/ui/inbox/7#m-12",
            &longest,
        ] {
            assert_eq!(signed_in_address(Some(page)), page);
        }
    }

    #[test]
    fn an_address_that_leads_elsewhere_is_not_followed() {
        let too_long = format!("/ui/search?q={}", "a".repeat(MAX_BYTES - 12));
        for (address, why) in [
            ("//example.com/ui/", "another site"),
            ("/v1/me", "no page"),
            ("/ui/../v1/me", "leads up"),
            ("/ui/./claims", "a dot"),
            ("/ui/%2e%2E/v1/me", "leads up, encoded"),
            ("/ui/.%2e/v1/me", "leads up, half of it encoded"),
            ("/ui/\\..\\v1/me", "leads up for a browser"),
            ("/ui/\t/claims", "a tab, which a browser drops"),
            ("/ui/ claims", "a space, which ends an address"),
            ("/ui/claims\r\nSet-Cookie: a=b", "a second header"),
            ("/ui/login?next=x", "the form again"),
            (too_long.as_str(), "longer than a link may be"),
            ("", "nothing"),
        ] {
            assert_eq!(signed_in_address(Some(address)), "/ui/", "{why}");
        }
    }
}
