//! The pages every list of the command line is read in: what `--limit` and `--cursor` ask for, and how
//! the next page is read.

use yw_client::api::PageRequest;

use crate::cli::PageArgs;

/// The page a command's `--limit` and `--cursor` ask for.
pub fn page_request(page: PageArgs) -> PageRequest {
    PageRequest {
        limit: page.limit,
        cursor: page.cursor,
    }
}

/// The line that tells a person how to read the page after this one, when there is one.
pub fn next_page_line(command: &str, next: Option<&str>, shrunk: bool) -> Option<String> {
    let next = next?;
    let fewer = if shrunk {
        " (this page holds fewer than asked, to stay small)"
    } else {
        ""
    };
    Some(format!("More{fewer}: yw {command} --cursor {next}"))
}
