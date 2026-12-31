//! `GET /ui/login`, `POST /ui/login` and `POST /ui/logout`: signing a browser in with a token, asking for a
//! link that signs it in by mail, and signing it out again.
//!
//! The page is protected before any session exists: rendering it sets a one-hour cookie
//! holding a fresh secret and prints the same secret in its forms, and what is sent is read only when
//! both agree. The cookie is `SameSite=Strict`, so a form another site posts arrives without it.
//! A token that is refused spends from the address's allowance of failed sign-ins, as a bad bearer
//! token does.
//!
//! Whoever asks for a link is told the same for every address, and before the server looks the address up:
//! neither the words nor the time it takes tells who is a member here. Asking spends from an allowance of
//! its own, whatever the address.
//!
//! The address of the page names the one a person comes back to, `next`. Its forms name no address
//! to post to, so the browser posts them to its own: `next` stays with it, however often the page is
//! shown again. It is judged where it is followed, in the answer to the post or in the link.

use std::net::IpAddr;
use std::time::{Duration, Instant};

use askama::Template;
use axum::Form;
use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use yw_app::AppError;
use yw_domain::notify::MailAddress;

use crate::auth::ClientAddress;
use crate::error::ApiError;
use crate::http::AppState;
use crate::rate_limit::retry_after_secs;
use crate::ui::assets::BUNDLE_HASH;
use crate::ui::cookies;
use crate::ui::look::Look;
use crate::ui::notice::{Problem, notice};
use crate::ui::render::{html, see_other};
use crate::ui::return_to::{mailed_address, signed_in_address};
use crate::ui::screen::Screen;
use crate::ui::session::{Resolved, SESSION_COOKIE, resolve, same_text, session_cookie};

/// The cookie that ties a sign-in to the form rendered for it.
pub const LOGIN_COOKIE: &str = "dibs_login";

/// The sign-in form a person who signed out comes to. Its script reads in the address that they did,
/// and drops what the tab kept for them.
const SIGNED_OUT: &str = "/ui/login?signed_out=1";

/// How long a rendered sign-in form can be submitted, in seconds.
const LOGIN_FORM_SECS: i64 = 3600;

/// Why the sign-in form is shown again. The wording of each is the template's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInProblem {
    /// The token is not one the service knows, or no longer works.
    BadToken,
    /// The token is an integration's, which has no browser session.
    Integration,
    /// The form was not rendered for this browser, or too long ago.
    FormExpired,
    /// Too many refused tokens from this address; the number is the minutes to wait.
    TooManyAttempts(u64),
    /// What was typed is no mail address.
    NoAddress,
    /// Too many links asked for from this address; the number is the minutes to wait.
    TooManyLinks(u64),
}

/// A field of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Token,
    Mail,
}

impl SignInProblem {
    /// The field with what it is about; `None` when whatever was typed is not at fault.
    fn field(self) -> Option<Field> {
        match self {
            Self::NoAddress | Self::TooManyLinks(_) => Some(Field::Mail),
            Self::BadToken | Self::Integration | Self::TooManyAttempts(_) => Some(Field::Token),
            Self::FormExpired => None,
        }
    }
}

/// What the page says beside its forms.
#[derive(Default)]
struct Said {
    problem: Option<SignInProblem>,
    /// The address a link was asked for.
    asked: Option<MailAddress>,
    /// The address as it was typed, which stays in its field.
    typed: String,
}

impl Said {
    /// That a request for a link came to nothing, with the address as it was typed.
    fn of_mail(problem: SignInProblem, typed: String) -> Self {
        Self {
            typed,
            ..Self::from(problem)
        }
    }

    fn is_token_refused(&self) -> bool {
        self.refused_field() == Some(Field::Token)
    }

    fn is_mail_refused(&self) -> bool {
        self.refused_field() == Some(Field::Mail)
    }

    fn refused_field(&self) -> Option<Field> {
        self.problem.and_then(SignInProblem::field)
    }
}

impl From<SignInProblem> for Said {
    fn from(problem: SignInProblem) -> Self {
        Self {
            problem: Some(problem),
            ..Self::default()
        }
    }
}

#[derive(Template)]
#[template(path = "login.html")]
struct LoginPage {
    assets: &'static str,
    csrf: String,
    look: Look,
    /// Whether a link can be asked for by mail.
    offers_mail: bool,
    said: Said,
}

/// The sign-in page, with a fresh form cookie.
fn login_page(state: &AppState, look: Look, status: StatusCode, said: Said) -> Response {
    let nonce = state.tokens.generate();
    let page = LoginPage {
        assets: BUNDLE_HASH,
        csrf: nonce.expose().to_owned(),
        look,
        offers_mail: state.app.sign_in_by_mail.is_offered(),
        said,
    };
    let mut response = html(status, &page);
    match cookies::set(LOGIN_COOKIE, nonce.expose(), LOGIN_FORM_SECS) {
        Ok(cookie) => {
            response.headers_mut().append(header::SET_COOKIE, cookie);
            response
        }
        Err(_) => ApiError::internal().into_response(),
    }
}

/// `GET /ui/login`: the sign-in page.
pub async fn form(State(state): State<AppState>, headers: HeaderMap) -> Response {
    login_page(&state, Look::of(&headers), StatusCode::OK, Said::default())
}

/// The fields of the page's forms: one sends `token`, the other `mail`.
#[derive(Deserialize)]
pub struct SignInForm {
    csrf: Option<String>,
    token: Option<String>,
    mail: Option<String>,
}

/// The part of the form's address that names the page to come back to.
#[derive(Deserialize)]
pub struct SignInQuery {
    next: Option<String>,
}

/// `POST /ui/login`: opens a browser session for the pasted token, or keeps the live one it opened in
/// this browser, and goes to the page `next` names, or to Now (`/ui/`) when it names none a person can
/// come back to; a refused token, an expired form or too many attempts show the page again with one
/// sentence. Where the form has a mail address, it sends a link there that signs in a member who allowed
/// it, and leads to the same page.
pub async fn sign_in(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    headers: HeaderMap,
    query: Result<Query<SignInQuery>, QueryRejection>,
    form: Result<Form<SignInForm>, FormRejection>,
) -> Response {
    let look = Look::of(&headers);
    let Ok(Form(form)) = form else {
        return login_page(
            &state,
            look,
            StatusCode::BAD_REQUEST,
            SignInProblem::FormExpired.into(),
        );
    };
    let issued = cookies::read(&headers, LOGIN_COOKIE);
    let fresh = matches!(
        (issued, form.csrf.as_deref()),
        (Some(issued), Some(sent)) if same_text(issued, sent)
    );
    if !fresh {
        return login_page(
            &state,
            look,
            StatusCode::FORBIDDEN,
            Said::of_mail(SignInProblem::FormExpired, form.mail.unwrap_or_default()),
        );
    }
    let next = query.ok().and_then(|Query(query)| query.next);
    if let Some(typed) = form.mail {
        let (status, said) = ask_for_link(&state, client, typed, next.as_deref());
        return login_page(&state, look, status, said);
    }
    if let Err(wait) = state.limiter.admit(client, Instant::now()) {
        return login_page(
            &state,
            look,
            StatusCode::TOO_MANY_REQUESTS,
            SignInProblem::TooManyAttempts(minutes_of(wait)).into(),
        );
    }
    let token = form.token.unwrap_or_default();
    let held = cookies::read(&headers, SESSION_COOKIE);
    match state.app.open_ui_session.execute(token.trim(), held).await {
        Ok(opened) => {
            let session = session_cookie(opened.secret.expose());
            let (Some(session), Ok(used)) = (session, cookies::clear(LOGIN_COOKIE)) else {
                return ApiError::internal().into_response();
            };
            let mut response = see_other(&signed_in_address(next.as_deref()));
            response.headers_mut().append(header::SET_COOKIE, session);
            response.headers_mut().append(header::SET_COOKIE, used);
            response
        }
        Err(AppError::Unauthorized) => {
            state.limiter.spend(client, Instant::now());
            login_page(&state, look, StatusCode::OK, SignInProblem::BadToken.into())
        }
        Err(AppError::Forbidden) => login_page(
            &state,
            look,
            StatusCode::OK,
            SignInProblem::Integration.into(),
        ),
        Err(error) => ApiError::from(error).into_response(),
    }
}

/// Has a link sent to the address typed, which leads to the page `next` names, and answers what the page
/// says of it. The link goes out after the answer. Where no link can be asked for, nothing is said or sent.
fn ask_for_link(
    state: &AppState,
    client: IpAddr,
    typed: String,
    next: Option<&str>,
) -> (StatusCode, Said) {
    if !state.app.sign_in_by_mail.is_offered() {
        return (StatusCode::OK, Said::default());
    }
    let Ok(address) = MailAddress::parse(typed.trim()) else {
        return (
            StatusCode::OK,
            Said::of_mail(SignInProblem::NoAddress, typed),
        );
    };
    if let Err(wait) = state.link_limiter.take(client, Instant::now()) {
        let problem = SignInProblem::TooManyLinks(minutes_of(wait));
        return (StatusCode::TOO_MANY_REQUESTS, Said::of_mail(problem, typed));
    }
    let app = state.app.clone();
    let (mailbox, page) = (address.clone(), mailed_address(next));
    tokio::spawn(async move {
        if let Err(error) = app.sign_in_by_mail.ask(&mailbox, &page).await {
            tracing::error!(code = error.code(), error = ?error, "a link to sign in could not be made");
        }
    });
    let said = Said {
        asked: Some(address),
        typed,
        ..Said::default()
    };
    (StatusCode::OK, said)
}

/// A time to wait as a person is told it.
fn minutes_of(wait: Duration) -> u64 {
    retry_after_secs(wait).div_ceil(60).max(1)
}

/// The fields of a form that carries only its token.
#[derive(Deserialize)]
pub struct TokenForm {
    csrf: Option<String>,
}

/// `POST /ui/logout`: ends the browser's session and goes to the sign-in form. A browser whose
/// session already ended is only sent there.
pub async fn sign_out(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Form<TokenForm>, FormRejection>,
) -> Response {
    let session = match resolve(&headers, &state).await {
        Resolved::Signed(session) => session,
        Resolved::Missing | Resolved::Ended => return signed_out(),
        Resolved::Failed(error) => return error.into_response(),
    };
    let sent = form.ok().and_then(|Form(form)| form.csrf);
    if !session.accepts(sent.as_deref()) {
        return notice(
            &state,
            &session,
            StatusCode::FORBIDDEN,
            Problem::FormExpired,
            Screen::Now,
            "/ui/",
        )
        .await;
    }
    match state.app.close_ui_session.execute(session.secret()).await {
        Ok(()) => signed_out(),
        Err(error) => ApiError::from(error).into_response(),
    }
}

/// The way to the sign-in form, removing the session cookie.
fn signed_out() -> Response {
    let mut response = see_other(SIGNED_OUT);
    if let Ok(clear) = cookies::clear(SESSION_COOKIE) {
        response.headers_mut().append(header::SET_COOKIE, clear);
    }
    response
}
