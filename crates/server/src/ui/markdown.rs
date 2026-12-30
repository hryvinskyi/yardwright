//! The texts that ship with the server, drawn from their Markdown.
//!
//! Headings of four levels, paragraphs, lists of one level, blocks of code, and inside a line code, bold,
//! links and pictures. Anything else, HTML above all, stays the text it is. A link leads to an `https`
//! address, to a page of this server or to another text of the same folder, and a picture is a file of that
//! folder; one from elsewhere stays text too.
//! What a member wrote is never drawn here: its marks have a parser of their own in the browser.

use askama::filters::{Html, escape};

/// How deep the headings go.
const LEVELS: usize = 4;

/// What begins and ends a block of code.
const FENCE: &str = "```";

/// Whether the items of a list are counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    Dotted,
    Counted,
}

impl List {
    const fn tag(self) -> &'static str {
        match self {
            Self::Dotted => "ul",
            Self::Counted => "ol",
        }
    }
}

/// A part of a text, with its words as they are written.
#[derive(Debug)]
enum Block {
    Heading(usize, String),
    Paragraph(String),
    List(List, Vec<String>),
    Code(String),
}

/// What a text can name beside the addresses of the web: the other files of its folder.
pub struct Folder {
    /// The page that shows a text, by the name of its file.
    pub page_of: fn(&str) -> Option<String>,
    /// The picture that a file holds.
    pub picture_of: fn(&str) -> Option<Picture>,
}

impl Folder {
    /// The folder of a text that names no file beside it.
    pub const EMPTY: Self = Self {
        page_of: |_| None,
        picture_of: |_| None,
    };
}

/// A picture of the pages in both themes, by the addresses it is served at.
pub struct Picture {
    pub light: String,
    pub dark: String,
}

/// `text` as HTML. A heading of the second level can be linked to, by the name GitHub gives it.
pub fn html(text: &str, folder: &Folder) -> String {
    let mut out = String::new();
    for block in blocks(text) {
        match block {
            Block::Heading(2, words) => {
                let (name, inner) = (anchor(&words), marked(&words, folder));
                out.push_str(&format!(r#"<h2 id="{name}">{inner}</h2>"#));
            }
            Block::Heading(level, words) => {
                element(&mut out, &format!("h{level}"), &marked(&words, folder));
            }
            Block::Paragraph(words) => element(&mut out, "p", &marked(&words, folder)),
            Block::List(list, items) => {
                let mut inner = String::new();
                for item in &items {
                    element(&mut inner, "li", &marked(item, folder));
                }
                element(&mut out, list.tag(), &inner);
            }
            Block::Code(code) => {
                let mut inner = String::new();
                element(&mut inner, "code", &escaped(&code));
                element(&mut out, "pre", &inner);
            }
        }
    }
    out
}

/// The blocks of `text`. A line that begins nothing goes on with the paragraph or the item before it.
fn blocks(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut goes_on = false;
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let line = line.trim_end();
        if line.is_empty() {
            goes_on = false;
        } else if line.starts_with(FENCE) {
            let code: Vec<&str> = lines
                .by_ref()
                .take_while(|line| line.trim_end() != FENCE)
                .collect();
            blocks.push(Block::Code(code.join("\n")));
            goes_on = false;
        } else if let Some((level, words)) = heading(line) {
            blocks.push(Block::Heading(level, words.to_owned()));
            goes_on = false;
        } else {
            if let Some((list, words)) = item(line) {
                begin_item(&mut blocks, list, words, goes_on);
            } else if let Some(words) = blocks.last_mut().filter(|_| goes_on).and_then(open_words) {
                words.push(' ');
                words.push_str(line.trim_start());
            } else {
                blocks.push(Block::Paragraph(line.trim_start().to_owned()));
            }
            goes_on = true;
        }
    }
    blocks
}

/// Puts an item into the list that is being read, or begins one with it.
fn begin_item(blocks: &mut Vec<Block>, list: List, words: &str, goes_on: bool) {
    let words = words.to_owned();
    if goes_on
        && let Some(Block::List(open, items)) = blocks.last_mut()
        && *open == list
    {
        items.push(words);
    } else {
        blocks.push(Block::List(list, vec![words]));
    }
}

/// The words that the next line may go on with.
fn open_words(block: &mut Block) -> Option<&mut String> {
    match block {
        Block::Paragraph(words) => Some(words),
        Block::List(_, items) => items.last_mut(),
        Block::Heading(..) | Block::Code(_) => None,
    }
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let words = line.trim_start_matches('#');
    let level = line.len() - words.len();
    let words = words.strip_prefix(' ')?;
    (1..=LEVELS).contains(&level).then_some((level, words))
}

fn item(line: &str) -> Option<(List, &str)> {
    if let Some(words) = line.strip_prefix("- ") {
        return Some((List::Dotted, words));
    }
    let (number, words) = line.split_once(". ")?;
    let is_number = !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then_some((List::Counted, words))
}

/// The name of a heading in an address: its letters, digits and hyphens, with hyphens for the spaces.
fn anchor(words: &str) -> String {
    words
        .chars()
        .filter_map(|letter| match letter {
            ' ' | '-' => Some('-'),
            _ => letter.is_alphanumeric().then_some(letter),
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// `words` with their marks drawn.
fn marked(words: &str, folder: &Folder) -> String {
    let mut out = String::new();
    let mut rest = words;
    while let Some(at) = rest.find(['`', '*', '!', '[']) {
        let (before, from_mark) = rest.split_at(at);
        out.push_str(&escaped(before));
        if let Some((drawn, after)) = mark(from_mark, folder) {
            out.push_str(&drawn);
            rest = after;
        } else {
            let mut letters = from_mark.chars();
            out.extend(letters.next());
            rest = letters.as_str();
        }
    }
    out.push_str(&escaped(rest));
    out
}

/// The mark that `text` begins with, drawn, and what stands after it; `None` when it is a mere letter.
fn mark<'a>(text: &'a str, folder: &Folder) -> Option<(String, &'a str)> {
    let mut out = String::new();
    if let Some(inner) = text.strip_prefix('`') {
        let (code, after) = inner.split_once('`')?;
        element(&mut out, "code", &escaped(code));
        return Some((out, after));
    }
    if let Some(inner) = text.strip_prefix("**") {
        let (bold, after) = inner.split_once("**")?;
        element(&mut out, "strong", &marked(bold, folder));
        return Some((out, after));
    }
    if let Some(inner) = text.strip_prefix("![") {
        let (words, after) = inner.split_once("](")?;
        let (file, after) = after.split_once(')')?;
        let Some(Picture { light, dark }) = (folder.picture_of)(file) else {
            return Some((escaped(&format!("![{words}]({file})")), after));
        };
        out.push_str(r#"<span class="guide-shot">"#);
        for (theme, address) in [("light", light), ("dark", dark)] {
            out.push_str(&format!(
                r#"<img class="guide-shot__{theme}" src="{}" alt="{}" width="736" height="460" loading="lazy">"#,
                escaped(&address),
                escaped(words)
            ));
        }
        out.push_str("</span>");
        return Some((out, after));
    }
    let (words, after) = text.strip_prefix('[')?.split_once("](")?;
    let (address, after) = after.split_once(')')?;
    if words.contains('[') {
        return None;
    }
    let (address, outside) = if address.starts_with("https://") {
        (escaped(address), r#" rel="noopener noreferrer""#)
    } else if address.starts_with("/ui/") {
        (escaped(address), "")
    } else {
        let (file, part) = match address.split_once('#') {
            Some((file, part)) => (file, format!("#{part}")),
            None => (address, String::new()),
        };
        (escaped(&((folder.page_of)(file)? + &part)), "")
    };
    let words = marked(words, folder);
    Some((
        format!(r#"<a href="{address}"{outside}>{words}</a>"#),
        after,
    ))
}

fn element(out: &mut String, tag: &str, inner: &str) {
    for part in ["<", tag, ">", inner, "</", tag, ">"] {
        out.push_str(part);
    }
}

fn escaped(text: &str) -> String {
    match escape(text, Html) {
        Ok(safe) => safe.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Folder, Picture};
    fn html(text: &str) -> String {
        let folder = Folder {
            page_of: |file| (file == "board.md").then(|| "/ui/help/board".to_owned()),
            picture_of: |file| {
                (file == "card.webp").then(|| Picture {
                    light: "/light.webp".to_owned(),
                    dark: "/dark.webp".to_owned(),
                })
            },
        };
        super::html(text, &folder)
    }

    #[test]
    fn a_text_is_read_as_blocks_and_a_line_goes_on_with_the_one_before_it() {
        let text = "## 1.0.0\n\nIt is\n  here.\n### New\n- One\n  thing\n- Two\n\n- Apart\n1. First\n2. Then\n\n```sh\n# a **line**\n\nyw login\n```\nAfter";
        assert_eq!(
            html(text),
            "<h2 id=\"100\">1.0.0</h2><p>It is here.</p><h3>New</h3><ul><li>One thing</li><li>Two</li></ul>\
             <ul><li>Apart</li></ul><ol><li>First</li><li>Then</li></ol>\
             <pre><code># a **line**\n\nyw login</code></pre><p>After</p>"
        );
    }

    #[test]
    fn marks_are_drawn_inside_each_other_and_not_inside_code() {
        let cases = [
            ("Run `yw **now**`.", "Run <code>yw **now**</code>."),
            (
                "**Read [`the` page](/ui/new)**",
                r#"<strong>Read <a href="/ui/new"><code>the</code> page</a></strong>"#,
            ),
            (
                "[a] and [b](https://example.com/?a=1&b=2)",
                r#"[a] and <a href="https://example.com/?a=1&#38;b=2" rel="noopener noreferrer">b</a>"#,
            ),
            ("2 * 3 and `open", "2 * 3 and `open"),
            (
                "[a card](board.md) and [its run](board.md#a-run)",
                r#"<a href="/ui/help/board">a card</a> and <a href="/ui/help/board#a-run">its run</a>"#,
            ),
        ];
        for (text, drawn) in cases {
            assert_eq!(html(text), format!("<p>{drawn}</p>"), "{text}");
        }
    }

    #[test]
    fn a_picture_of_the_folder_is_there_for_both_themes_with_its_words() {
        assert_eq!(
            html("![A \"card\"](card.webp)"),
            concat!(
                r#"<p><span class="guide-shot"><img class="guide-shot__light" src="/light.webp" alt="A &#34;card&#34;" width="736" height="460" loading="lazy">"#,
                r#"<img class="guide-shot__dark" src="/dark.webp" alt="A &#34;card&#34;" width="736" height="460" loading="lazy"></span></p>"#
            )
        );
    }

    #[test]
    fn a_heading_is_linked_to_by_its_words() {
        assert_eq!(
            html("## My machine doesn't listen, `yw` says"),
            r#"<h2 id="my-machine-doesnt-listen-yw-says">My machine doesn&#39;t listen, <code>yw</code> says</h2>"#
        );
    }

    #[test]
    fn html_and_a_link_that_leads_elsewhere_stay_text() {
        let cases = [
            (
                "<script>alert(1)</script>",
                "&#60;script&#62;alert(1)&#60;/script&#62;",
            ),
            (
                "`<b>` **<i>**",
                "<code>&#60;b&#62;</code> <strong>&#60;i&#62;</strong>",
            ),
            ("[x](javascript:alert)", "[x](javascript:alert)"),
            ("[x](http://example.com)", "[x](http://example.com)"),
            ("[x](//example.com/ui/)", "[x](//example.com/ui/)"),
            ("[x](../secret.md)", "[x](../secret.md)"),
            (
                "![x](https://example.com/x.png)!",
                "![x](https://example.com/x.png)!",
            ),
            (
                r#"[x](/ui/" onclick="a)"#,
                r#"<a href="/ui/&#34; onclick=&#34;a">x</a>"#,
            ),
        ];
        for (text, drawn) in cases {
            assert_eq!(html(text), format!("<p>{drawn}</p>"), "{text}");
        }
    }
}
