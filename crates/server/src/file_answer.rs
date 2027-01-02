//! How a file somebody attached, a document, or a picture of a run is served: always as data. A browser shows a
//! picture and saves everything else, and nothing in a file runs in a page of this service, whatever it
//! is called and whatever address it is opened at.

use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout_at};

use yw_app::ports::KeptWordPicture;
use yw_app::{Actor, AppError};
use yw_domain::document::{DocumentKind, DocumentPath, DocumentVersion};
use yw_domain::ids::{ConflictId, ProjectId};
use yw_domain::item::{AttachedFile, FileKind};
use yw_domain::run::RunKey;
use yw_domain::run::view::PictureDigest;

use crate::error::ApiError;
use crate::file_traffic::{FileTraffic, Place};
use crate::percent::query_value;

/// The content security policy of a file: it loads nothing, runs nothing and is framed nowhere.
pub const FILE_SECURITY_POLICY: &str = "default-src 'none'; sandbox; frame-ancestors 'none'";

/// How many bytes of a file are handed to the connection at a time.
const CHUNK: usize = 64 * 1024;

/// What an answer says of the content it carries.
pub struct Served {
    /// What a browser saves it as; `None` leaves that to the page that links to it, whose name for it a
    /// name given here would replace.
    name: Option<String>,
    kind: FileKind,
    /// The tag of the content: whatever else is served at the same address, at any time, has another.
    tag: String,
}

impl Served {
    /// A file of an item. Two projects of one address may have a file of the same number each, so its
    /// tag names the project too.
    pub fn file(project: ProjectId, file: &AttachedFile) -> Self {
        Self {
            name: Some(file.name.as_str().to_owned()),
            kind: file.kind,
            tag: format!("\"{project}-{}\"", file.id),
        }
    }

    /// What a version of a document holds, always to be saved.
    pub fn version(project: ProjectId, version: &DocumentVersion) -> Self {
        Self::of_document(&version.path, format!("\"{project}-v{}\"", version.id))
    }

    /// The edition of a conflict that is not in its document, which lies at `path`.
    pub fn edition(project: ProjectId, conflict: ConflictId, path: &DocumentPath) -> Self {
        Self::of_document(path, format!("\"{project}-c{conflict}\""))
    }

    fn of_document(path: &DocumentPath, tag: String) -> Self {
        let name = path.as_str().rsplit('/').next();
        Self {
            name: name.map(str::to_owned),
            kind: match path.kind() {
                DocumentKind::Note => FileKind::Text,
                DocumentKind::File => FileKind::Other,
            },
            tag,
        }
    }

    /// A picture that the story of a run in the project names.
    pub fn picture(project: ProjectId, sha256: &PictureDigest) -> Self {
        Self {
            name: None,
            kind: FileKind::Png,
            tag: format!("\"{project}-{sha256}\""),
        }
    }

    /// A picture a member added to what they say to a run in the project. Its key names it in that run
    /// alone, and can name another picture once this one is gone, so its tag names the run and the
    /// moment it was added too.
    pub fn word_picture(project: ProjectId, run: &RunKey, kept: &KeptWordPicture) -> Self {
        let picture = &kept.picture;
        let added_at = kept.added_at.unix_timestamp_nanos();
        Self {
            name: Some(picture.name.as_str().to_owned()),
            kind: picture.kind,
            tag: format!("\"{project}-{run}-{}-{added_at}\"", picture.key),
        }
    }
}

/// The answer that carries what `served` tells of to `actor`, who may read it: `304` without the
/// content when they have it, or the `content`, which is read once their turn came.
///
/// # Errors
/// `too_many_downloads` when no turn came; and the refusals of `content`.
pub async fn serve(
    files: &FileTraffic,
    actor: &Actor,
    served: &Served,
    asked: &HeaderMap,
    content: impl Future<Output = Result<Vec<u8>, AppError>>,
) -> Result<Response, ApiError> {
    let mut headers = file_headers(served);
    if holds(asked, &served.tag) {
        return Ok((StatusCode::NOT_MODIFIED, headers).into_response());
    }
    let turn = files.downloads.take(actor).await;
    let place = turn.ok_or_else(ApiError::too_many_downloads)?;
    let content = content.await?;
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(content.len()));
    let body = file_body(content, place, files.timeout);
    Ok((StatusCode::OK, headers, body).into_response())
}

/// The headers a file is served with, wherever it is served.
fn file_headers(served: &Served) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in [
        (header::CONTENT_TYPE, served.kind.media_type()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CONTENT_SECURITY_POLICY, FILE_SECURITY_POLICY),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, "private, no-cache"),
        (
            header::HeaderName::from_static("cross-origin-resource-policy"),
            "same-origin",
        ),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    let shown = if served.kind.is_picture() {
        "inline"
    } else {
        "attachment"
    };
    let disposition = match &served.name {
        Some(name) => disposition(shown, name)
            .unwrap_or_else(|| HeaderValue::from_static("attachment; filename=\"file\"")),
        None => HeaderValue::from_static(shown),
    };
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    if let Ok(tag) = HeaderValue::from_str(&served.tag) {
        headers.insert(header::ETAG, tag);
    }
    headers
}

/// The name in plain letters, for a client that reads nothing else, and in full.
fn disposition(shown: &str, name: &str) -> Option<HeaderValue> {
    let plain: String = name
        .chars()
        .map(|c| match c {
            '"' | '\\' => '_',
            ' '..='~' => c,
            _ => '_',
        })
        .collect();
    let full = query_value(name);
    HeaderValue::from_str(&format!(
        "{shown}; filename=\"{plain}\"; filename*=UTF-8''{full}"
    ))
    .ok()
}

/// Whether the asker has the content of this tag already, by the tags that the request names.
pub fn holds(asked: &HeaderMap, tag: &str) -> bool {
    let mut named = asked
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim);
    named.any(|named| named == "*" || named.strip_prefix("W/").unwrap_or(named) == tag)
}

/// The content as the body of an answer, handed over as fast as it is taken. The file keeps its
/// `place` until then; one not taken whole within `limit` is broken off, so that a reader who
/// stopped reading holds neither.
pub fn file_body(content: Vec<u8>, place: Place, limit: Duration) -> Body {
    let (sender, receiver) = mpsc::channel::<Bytes>(1);
    let until = Instant::now() + limit;
    tokio::spawn(async move {
        let _place = place;
        let mut rest = Bytes::from(content);
        while !rest.is_empty() {
            let chunk = rest.split_to(rest.len().min(CHUNK));
            if !matches!(timeout_at(until, sender.send(chunk)).await, Ok(Ok(()))) {
                return;
            }
        }
    });
    Body::from_stream(futures_util::stream::unfold(receiver, |mut chunks| async {
        let chunk = chunks.recv().await?;
        Some((Ok::<_, std::convert::Infallible>(chunk), chunks))
    }))
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt;
    use time::OffsetDateTime;

    use yw_app::token::TokenHash;
    use yw_domain::ids::{FileId, ItemId, MemberId};
    use yw_domain::item::{FileName, FilePlace};
    use yw_domain::member::Role;

    use crate::file_traffic::{FileTraffic, FileTrafficOptions, Lanes};

    use super::*;

    fn file(name: &str, content: &[u8]) -> AttachedFile {
        AttachedFile {
            id: FileId(21),
            item: ItemId(42),
            place: FilePlace::Item,
            name: FileName::parse(name).unwrap(),
            kind: FileKind::of(content),
            size: 640,
            by: MemberId(2),
            at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn a_picture_is_shown_and_everything_else_is_saved_whatever_it_is_called() {
        let png = b"\x89PNG\r\n\x1a\n";
        for (name, content, media_type, shown) in [
            ("page.html", &png[..], "image/png", "inline"),
            (
                "evil.html",
                b"<script>alert(1)</script>",
                "text/plain; charset=utf-8",
                "attachment",
            ),
            (
                "totals.png",
                b"MZ\0\x01",
                "application/octet-stream",
                "attachment",
            ),
        ] {
            let headers = file_headers(&Served::file(ProjectId(1), &file(name, content)));
            assert_eq!(headers[header::CONTENT_TYPE], media_type, "{name}");
            let disposition = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
            assert!(disposition.starts_with(shown), "{name}: {disposition}");
        }
    }

    #[test]
    fn a_name_is_written_in_plain_letters_and_in_full() {
        let file = file("Звіт \"1\"; 50%.txt", b"1");
        let headers = file_headers(&Served::file(ProjectId(1), &file));
        assert_eq!(
            headers[header::CONTENT_DISPOSITION],
            "attachment; filename=\"____ _1_; 50%.txt\"; \
             filename*=UTF-8''%D0%97%D0%B2%D1%96%D1%82%20%221%22%3B%2050%25.txt"
        );
    }

    #[tokio::test]
    async fn a_reader_who_stopped_reading_gives_the_place_back_and_gets_no_whole_file() {
        let one = Lanes {
            all: 1,
            per_member: 1,
        };
        let places = FileTraffic::new(FileTrafficOptions {
            downloads: one,
            patience: Duration::from_secs(60),
            ..FileTrafficOptions::default()
        })
        .downloads;
        let reader = Actor {
            project: ProjectId(1),
            member: MemberId(2),
            role: Role::Member,
            token: TokenHash::new("hash:bob".to_owned()),
        };
        let content = vec![7; 5 * CHUNK + 1];
        let place = places.take(&reader).await.unwrap();
        let taken = file_body(content.clone(), place, Duration::from_secs(60));
        let taken = taken.collect().await.unwrap().to_bytes();
        assert_eq!(taken, content);

        let place = places.take(&reader).await.unwrap();
        let left = file_body(content.clone(), place, Duration::from_millis(200));
        let next = places.take(&reader);
        tokio::pin!(next);
        let early = tokio::time::timeout(Duration::from_millis(20), &mut next).await;
        assert!(early.is_err(), "the file is still being given out");
        assert!(next.await.is_some());
        let left = left.collect().await.unwrap().to_bytes();
        assert!(left.len() < content.len(), "{}", left.len());
    }

    #[test]
    fn only_the_tag_of_this_file_of_this_project_says_the_asker_has_it() {
        let served = Served::file(ProjectId(1), &file("a.txt", b"a"));
        let asks = |tags: &str| {
            let mut asked = HeaderMap::new();
            asked.insert(header::IF_NONE_MATCH, HeaderValue::from_str(tags).unwrap());
            holds(&asked, &served.tag)
        };
        assert!(asks("\"1-21\""));
        assert!(asks("\"1-20\", W/\"1-21\""));
        assert!(asks("*"));
        assert!(!asks("\"2-21\""));
        assert!(!asks("1-21"));
        assert!(!holds(&HeaderMap::new(), &served.tag));
    }
}
