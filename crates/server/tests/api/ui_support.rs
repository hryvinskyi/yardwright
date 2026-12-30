//! What the tests of the pages share: requests a browser sends, with its cookies and its forms,
//! the answer read as text, signing in through the form, and a project to sign in to.

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};

use yw_domain::member::Role;
use yw_server::ui::{FORM_TOKEN_HEADER, LOGIN_COOKIE, SESSION_COOKIE};

use crate::support::{Answer, PEER, Person, World, request, two_repositories};

/// An answer read as text.
pub(crate) struct Page {
    pub(crate) status: StatusCode,
    pub(crate) headers: HeaderMap,
    pub(crate) text: String,
}

impl Page {
    /// The value of the cookie this answer sets under `name`, if it sets one.
    pub(crate) fn set_cookie(&self, name: &str) -> Option<String> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find_map(|value| {
                let (pair, _) = value.split_once(';').unwrap_or((value, ""));
                let (key, value) = pair.split_once('=')?;
                (key == name).then(|| value.to_owned())
            })
    }

    /// The whole `Set-Cookie` line of the cookie `name`.
    pub(crate) fn set_cookie_line(&self, name: &str) -> Option<String> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find(|value| value.starts_with(&format!("{name}=")))
            .map(ToOwned::to_owned)
    }

    /// The value of the first hidden form token on the page.
    pub(crate) fn form_token(&self) -> String {
        let start = self
            .text
            .find(r#"name="csrf" value=""#)
            .unwrap_or_else(|| panic!("no form token in {}", self.text))
            + r#"name="csrf" value=""#.len();
        let end = self.text[start..].find('"').unwrap() + start;
        self.text[start..end].to_owned()
    }

    /// The hidden fields of the first form of the page that is sent to `action`, as names and values.
    pub(crate) fn hidden_fields(&self, action: &str) -> Vec<(&str, &str)> {
        let (_, form) = self
            .text
            .split_once(&format!(r#" action="{action}""#))
            .unwrap_or_else(|| panic!("no form to {action} in {}", self.text));
        let (form, _) = form.split_once("</form>").unwrap();
        form.split(r#"<input type="hidden" name=""#)
            .skip(1)
            .map(|input| {
                let (name, rest) = input.split_once('"').unwrap();
                let (_, value) = rest.split_once(r#"value=""#).unwrap();
                (name, value.split_once('"').unwrap().0)
            })
            .collect()
    }

    /// The member the page says it was drawn for.
    pub(crate) fn member(&self) -> &str {
        let (_, after) = self
            .text
            .split_once(r#" data-member=""#)
            .unwrap_or_else(|| panic!("no member in {}", self.text));
        after.split_once('"').unwrap().0
    }

    /// What the entry of the screen at `path` says in the rail's navigation, as markup.
    pub(crate) fn entry(&self, path: &str) -> &str {
        self.entry_link(path).1
    }

    /// Whether the rail says that the screen at `path` is the one shown.
    pub(crate) fn is_at(&self, path: &str) -> bool {
        self.entry_link(path).0.contains(r#" aria-current="page""#)
    }

    /// The link to the screen at `path` in the rail's navigation: its attributes, and what it says.
    fn entry_link(&self, path: &str) -> (&str, &str) {
        let (_, rail) = self
            .text
            .split_once(r#"<nav class="nav" aria-label="Main">"#)
            .unwrap_or_else(|| panic!("no navigation in {}", self.text));
        let (nav, _) = rail.split_once("</nav>").unwrap();
        let (_, link) = nav
            .split_once(&format!(r#"<a href="{path}""#))
            .unwrap_or_else(|| panic!("no {path} in {nav}"));
        let (attributes, rest) = link.split_once('>').unwrap();
        (attributes, rest.split_once("</a>").unwrap().0)
    }

    /// Where a redirect goes.
    pub(crate) fn location(&self) -> &str {
        self.headers[header::LOCATION].to_str().unwrap()
    }
}

/// Form-encodes the pairs.
pub(crate) fn form(pairs: &[(&str, &str)]) -> String {
    let encode = |text: &str| {
        text.bytes()
            .map(|byte| {
                if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                    char::from(byte).to_string()
                } else {
                    format!("%{byte:02X}")
                }
            })
            .collect::<String>()
    };
    pairs
        .iter()
        .map(|(key, value)| format!("{}={}", encode(key), encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Sends a request with these cookies (`name=value; …`) and, when given, a form body.
pub(crate) async fn fetch(
    world: &World,
    method: Method,
    path: &str,
    cookie: Option<&str>,
    body: Option<String>,
) -> Page {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let request = match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(body))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let response = world.open(request).await;
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    Page {
        status,
        headers,
        text: String::from_utf8(bytes.to_vec()).unwrap(),
    }
}

/// A browser signed in as someone: its cookie and the form token its pages carry.
pub(crate) struct Browser {
    pub(crate) cookie: String,
    pub(crate) token: String,
}

impl Browser {
    pub(crate) async fn get(&self, world: &World, path: &str) -> Page {
        fetch(world, Method::GET, path, Some(&self.cookie), None).await
    }

    pub(crate) async fn post(&self, world: &World, path: &str, pairs: &[(&str, &str)]) -> Page {
        fetch(
            world,
            Method::POST,
            path,
            Some(&self.cookie),
            Some(form(pairs)),
        )
        .await
    }

    /// What a script of a page of this browser sends: JSON, with the page's form token.
    pub(crate) async fn script(
        &self,
        world: &World,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Answer {
        self.script_as(world, method, path, body, Some(&self.token))
            .await
    }

    /// As [`Browser::script`], with `token` in the place of the page's.
    pub(crate) async fn script_as(
        &self,
        world: &World,
        method: Method,
        path: &str,
        body: Option<Value>,
        token: Option<&str>,
    ) -> Answer {
        let mut request = request(method, path, None, body.map(|body| body.to_string()));
        let headers = request.headers_mut();
        headers.insert(header::COOKIE, self.cookie.parse().unwrap());
        if let Some(token) = token {
            headers.insert(FORM_TOKEN_HEADER, token.parse().unwrap());
        }
        world.send(request, PEER).await
    }
}

/// The page at `path` that lets somebody in with a link, opened in a browser that has the cookies `held`
/// besides `cookie`, which ties what the page asks to that browser.
pub(crate) async fn opened_entrance(
    world: &World,
    path: &str,
    cookie: &str,
    held: Option<&str>,
) -> (Browser, Page) {
    let shown = fetch(world, Method::GET, path, held, None).await;
    assert_eq!(shown.status, StatusCode::OK, "{}", shown.text);
    assert_eq!(shown.headers[header::REFERRER_POLICY], "no-referrer");
    assert_eq!(shown.headers[header::CACHE_CONTROL], "no-store");
    let given = shown.set_cookie(cookie).unwrap();
    let (_, token) = shown.text.split_once(r#" data-form-token=""#).unwrap();
    let (token, _) = token.split_once('"').unwrap();
    assert_eq!(token, given);
    let own = format!("{cookie}={given}");
    let browser = Browser {
        cookie: held.map_or_else(|| own.clone(), |held| format!("{held}; {own}")),
        token: given,
    };
    (browser, shown)
}

/// The session cookie an answer sets, as a browser sends it back.
pub(crate) fn session_of(answer: &Answer) -> String {
    let set = answer.headers.get_all(header::SET_COOKIE).iter();
    let session = set
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with(&format!("{SESSION_COOKIE}=")));
    session.unwrap().to_owned()
}

/// Whether the session a browser has under these cookies is a live one.
pub(crate) async fn is_live(world: &World, cookie: &str) -> bool {
    let checked = fetch(world, Method::GET, "/ui/session", Some(cookie), None).await;
    checked.status.is_success()
}

/// Renders the sign-in form and posts `token` with the form's cookie; answers the post's answer.
pub(crate) async fn post_sign_in(world: &World, token: &str) -> Page {
    post_sign_in_at(world, "/ui/login", token).await
}

/// As [`post_sign_in`], with the form at `address`: it names no other place to post to.
pub(crate) async fn post_sign_in_at(world: &World, address: &str, token: &str) -> Page {
    let shown = fetch(world, Method::GET, address, None, None).await;
    assert_eq!(shown.status, StatusCode::OK);
    let nonce = shown.set_cookie(LOGIN_COOKIE).unwrap();
    assert_eq!(shown.form_token(), nonce);
    fetch(
        world,
        Method::POST,
        address,
        Some(&format!("{LOGIN_COOKIE}={nonce}")),
        Some(form(&[("csrf", &nonce), ("token", token)])),
    )
    .await
}

/// Signs `who` in through the form.
pub(crate) async fn sign_in(world: &World, who: &Person) -> Browser {
    let signed = post_sign_in(world, &format!("  {}\n", who.token)).await;
    assert_eq!(signed.status, StatusCode::SEE_OTHER, "{}", signed.text);
    assert_eq!(signed.location(), "/ui/");
    let secret = signed.set_cookie(SESSION_COOKIE).unwrap();
    let cookie = format!("{SESSION_COOKIE}={secret}");
    let status = fetch(world, Method::GET, "/ui/", Some(&cookie), None).await;
    assert_eq!(status.status, StatusCode::OK, "{}", status.text);
    Browser {
        token: status.form_token(),
        cookie,
    }
}

/// A project with alice (admin) and bob, its settings declaring two repositories.
pub(crate) async fn team() -> (World, Person, Person) {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    world.settings(&alice, two_repositories()).await;
    (world, alice, bob)
}

pub(crate) async fn claim(world: &World, who: &Person, session: u64, item: u64, areas: Value) {
    let answer = world
        .post(
            who,
            &format!("/v1/items/{item}/claim"),
            json!({"session_id": session, "areas": areas}),
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
}
