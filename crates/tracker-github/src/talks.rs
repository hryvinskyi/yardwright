//! What the reviewers of a pull request say at its lines, read through GitHub's graph interface: the
//! other one does not tell which conversations are settled.

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;
use time::Duration;

use yw_app::ports::{
    IssueAt, LineSide, MOST_TALK_CHARS, MOST_TALK_COMMENTS, MOST_TALKS, Read, ReviewReader,
    ReviewTalk, ReviewTalks, TalkComment, TrackerError,
};
use yw_app::tracker_token::TrackerToken;
use yw_domain::member::ExternalLogin;

use crate::GitHubTracker;
use crate::board::issue_variables;
use crate::transport::{Effect, decode_value, unexpected};
use crate::wire::time;

const TALKS_QUERY: &str = "query ReviewTalks($owner: String!, $name: String!, $number: Int!, \
    $talks: Int!, $comments: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      reviewThreads(last: $talks) {
        pageInfo { hasPreviousPage }
        nodes {
          isResolved path line originalLine diffSide
          comments(first: $comments) {
            pageInfo { hasNextPage }
            nodes { body url createdAt diffHunk author { login } }
          }
        }
      }
    }
  }
}";

#[derive(Deserialize)]
struct WireAnswer {
    repository: Option<WireRepo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireRepo {
    pull_request: Option<WirePull>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WirePull {
    review_threads: WireThreads,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireThreads {
    page_info: WirePage,
    nodes: Vec<WireThread>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct WirePage {
    has_previous_page: bool,
    has_next_page: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireThread {
    is_resolved: bool,
    path: String,
    line: Option<u32>,
    original_line: Option<u32>,
    diff_side: String,
    comments: WireComments,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireComments {
    page_info: WirePage,
    nodes: Vec<WireComment>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireComment {
    body: String,
    url: String,
    created_at: String,
    diff_hunk: String,
    author: Option<WireAuthor>,
}

#[derive(Deserialize)]
struct WireAuthor {
    login: String,
}

/// The line a hunk ends with, which is the one its comment is about, without its mark. A line of a
/// file whose lines end in `\r\n` keeps its `\r`, as it does in the hunks of a change.
fn last_line(hunk: &str) -> String {
    let line = hunk.lines().last().unwrap_or_default();
    line.chars().skip(1).collect()
}

fn comment_of(wire: WireComment) -> Result<TalkComment, TrackerError> {
    let text = wire.body.replace("\r\n", "\n");
    let mut characters = text.chars();
    let body: String = characters.by_ref().take(MOST_TALK_CHARS).collect();
    Ok(TalkComment {
        author: wire
            .author
            .and_then(|author| ExternalLogin::parse(&author.login).ok()),
        cut: characters.next().is_some(),
        body,
        at: time(&wire.created_at)?,
        url: wire.url,
    })
}

fn talk_of(wire: WireThread) -> Result<ReviewTalk, TrackerError> {
    let side = match wire.diff_side.as_str() {
        "LEFT" => LineSide::Old,
        "RIGHT" => LineSide::Now,
        _ => return Err(unexpected("the side of a reviewer's comment")),
    };
    let line = wire.line.or(wire.original_line);
    let first = wire.comments.nodes.first();
    Ok(ReviewTalk {
        path: wire.path,
        side,
        line,
        quote: first
            .filter(|_| line.is_some())
            .map(|comment| last_line(&comment.diff_hunk))
            .unwrap_or_default(),
        settled: wire.is_resolved,
        comments: wire
            .comments
            .nodes
            .into_iter()
            .map(comment_of)
            .collect::<Result<_, _>>()?,
    })
}

#[async_trait]
impl ReviewReader for GitHubTracker {
    async fn review_talks(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
        deadline: Duration,
    ) -> Result<Read<ReviewTalks>, TrackerError> {
        let mut variables = issue_variables(pull);
        variables["talks"] = json!(MOST_TALKS);
        variables["comments"] = json!(MOST_TALK_COMMENTS);
        let (data, allowance) = self
            .transport
            .graph_within(
                token,
                TALKS_QUERY,
                variables,
                Effect::Read,
                Some(std::time::Duration::try_from(deadline).unwrap_or_default()),
            )
            .await?;
        let answer: WireAnswer = decode_value(data, "a pull request's conversations")?;
        let threads = answer
            .repository
            .and_then(|repository| repository.pull_request)
            .ok_or_else(|| TrackerError::Refused {
                reason: format!("{}#{} is no pull request", pull.repo, pull.number),
            })?
            .review_threads;
        let more = threads.page_info.has_previous_page
            || threads
                .nodes
                .iter()
                .any(|thread| thread.comments.page_info.has_next_page);
        let talks = threads
            .nodes
            .into_iter()
            .map(talk_of)
            .collect::<Result<_, _>>()?;
        Ok(Read {
            value: ReviewTalks { talks, more },
            allowance,
        })
    }
}
