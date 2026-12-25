//! How a file somebody attached is served: always as data. A browser shows a picture and saves
//! everything else, and nothing in a file runs in a page of this service, whatever it is called and
//! whatever address it is opened at.

use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, header};
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout_at};

use yw_domain::ids::ProjectId;
use yw_domain::item::{AttachedFile, FileName};

use crate::file_traffic::Place;
use crate::percent::query_value;

/// The content security policy of a file: it loads nothing, runs nothing and is framed nowhere.
pub const FILE_SECURITY_POLICY: &str = "default-src 'none'; sandbox; frame-ancestors 'none'";

/// How many bytes of a file are handed to the connection at a time.
const CHUNK: usize = 64 * 1024;

/// The tag of a file's content, which never changes. Two projects of one address may have a file of
/// the same number each, so the tag names the project too.
fn tag(project: ProjectId, file: &AttachedFile) -> String {
    format!("\"{project}-{}\"", file.id)
}

/// The headers a file is served with, wherever it is served.
pub fn file_headers(project: ProjectId, file: &AttachedFile) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in [
        (header::CONTENT_TYPE, file.kind.media_type()),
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
    let shown = if file.kind.is_picture() {
        "inline"
    } else {
        "attachment"
    };
    let disposition = disposition(shown, &file.name)
        .unwrap_or_else(|| HeaderValue::from_static("attachment; filename=\"file\""));
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    if let Ok(tag) = HeaderValue::from_str(&tag(project, file)) {
        headers.insert(header::ETAG, tag);
    }
    headers
}

/// The name in plain letters, for a client that reads nothing else, and in full.
fn disposition(shown: &str, name: &FileName) -> Option<HeaderValue> {
    let plain: String = name
        .as_str()
        .chars()
        .map(|c| match c {
            '"' | '\\' => '_',
            ' '..='~' => c,
            _ => '_',
        })
        .collect();
    let full = query_value(name.as_str());
    HeaderValue::from_str(&format!(
        "{shown}; filename=\"{plain}\"; filename*=UTF-8''{full}"
    ))
    .ok()
}

/// Whether the asker has the content already, by the tags it names.
pub fn has_it(asked: &HeaderMap, project: ProjectId, file: &AttachedFile) -> bool {
    let tag = tag(project, file);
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

    use yw_app::Actor;
    use yw_app::token::TokenHash;
    use yw_domain::ids::{FileId, ItemId, MemberId};
    use yw_domain::item::{FileKind, FilePlace};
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
            let headers = file_headers(ProjectId(1), &file(name, content));
            assert_eq!(headers[header::CONTENT_TYPE], media_type, "{name}");
            let disposition = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
            assert!(disposition.starts_with(shown), "{name}: {disposition}");
        }
    }

    #[test]
    fn a_name_is_written_in_plain_letters_and_in_full() {
        let headers = file_headers(ProjectId(1), &file("Звіт \"1\"; 50%.txt", b"1"));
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
        let file = file("a.txt", b"a");
        let asks = |tags: &str| {
            let mut asked = HeaderMap::new();
            asked.insert(header::IF_NONE_MATCH, HeaderValue::from_str(tags).unwrap());
            has_it(&asked, ProjectId(1), &file)
        };
        assert!(asks("\"1-21\""));
        assert!(asks("\"1-20\", W/\"1-21\""));
        assert!(asks("*"));
        assert!(!asks("\"2-21\""));
        assert!(!asks("1-21"));
        assert!(!has_it(&HeaderMap::new(), ProjectId(1), &file));
    }
}
