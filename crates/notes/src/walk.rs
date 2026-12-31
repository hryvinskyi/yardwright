//! One pass over the Markdown of a document: its outermost blocks, its links, and what of its text does not
//! count when a paragraph is known again.

use std::collections::HashMap;
use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, OffsetIter, Options, Parser, Tag, TagEnd};

use crate::link::{Link, OpenLink, WrittenTarget};
use crate::mention::{Mention, code_said, mentions_of};
use crate::place::Span;

/// What an outermost block is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlockKind {
    Heading(u8),
    Text,
    Item,
    Table,
    Code,
    Quote,
    Footnote,
    Html,
}

#[derive(Debug)]
pub(crate) struct Block {
    pub(crate) kind: BlockKind,
    pub(crate) span: Span,
}

/// A name of a block, `^name` at its end or on a line below it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub name: String,
    pub span: Span,
    /// What it names.
    pub names: Span,
}

/// Code whose spaces count.
#[derive(Debug)]
pub(crate) struct CodeText {
    pub(crate) span: Span,
    pub(crate) language: String,
    pub(crate) text: String,
}

/// What stands in the text and says nothing of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dress {
    /// The mark of a list's item.
    Item,
    /// A label, the signs of a quote, or the line that says how a table's columns stand.
    Other,
}

/// What one pass found.
#[derive(Debug, Default)]
pub(crate) struct Walked {
    pub(crate) blocks: Vec<Block>,
    /// The words of each heading, in the order of the blocks.
    pub(crate) titles: Vec<String>,
    pub(crate) labels: Vec<Label>,
    pub(crate) codes: Vec<CodeText>,
    pub(crate) dress: Vec<(Span, Dress)>,
    pub(crate) links: Vec<Link>,
    pub(crate) mentions: Vec<Mention>,
}

/// The pass over `text`, whose Markdown begins at the byte `from`.
pub(crate) fn walked(text: &str, from: usize) -> Walked {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_WIKILINKS;
    let body = text.get(from..).unwrap_or_default();
    let events = Parser::new_ext(body, options).into_offset_iter();
    let mut walk = Walk::new(text, from);
    walk.over(events);
    let mut found = walk.found;
    found.dress.sort_by_key(|(span, _)| span.start);
    found
}

struct Walk<'t> {
    text: &'t str,
    from: usize,
    found: Walked,
    /// How many blocks are open.
    depth: usize,
    /// The outermost block that is open; the list for its items.
    outermost: Span,
    /// The outermost block right above, which a label on a line of its own names.
    above: Option<Span>,
    items: Vec<Span>,
    quotes: usize,
    is_in_heading: bool,
    is_in_code: bool,
    is_in_table: bool,
    /// The inline text that is not ended.
    leaf: Option<Span>,
    /// Text without a sign of Markdown in it.
    run: Option<Span>,
    struck: usize,
    /// The links that are open, one inside another.
    links: Vec<OpenLink>,
    wiki: usize,
    /// What the definitions lead to, by where they stand.
    definitions: HashMap<usize, Option<WrittenTarget>>,
    /// Where the words end before each end of something that has a label.
    ends: HashMap<usize, usize>,
}

impl<'t> Walk<'t> {
    fn new(text: &'t str, from: usize) -> Self {
        Self {
            text,
            from,
            found: Walked::default(),
            depth: 0,
            outermost: Span::empty(from),
            above: None,
            items: Vec::new(),
            quotes: 0,
            is_in_heading: false,
            is_in_code: false,
            is_in_table: false,
            leaf: None,
            run: None,
            struck: 0,
            links: Vec::new(),
            wiki: 0,
            definitions: HashMap::new(),
            ends: HashMap::new(),
        }
    }

    fn over(&mut self, mut events: OffsetIter<'_>) {
        while let Some((event, range)) = events.next() {
            let span = self.placed(&range);
            match event {
                Event::Start(tag) => self.start(tag, span),
                Event::End(tag) => self.end(tag, span, &events),
                Event::Text(words) if self.is_in_code => {
                    if let Some(code) = self.found.codes.last_mut() {
                        code.text.push_str(&words);
                    }
                }
                Event::Text(words) => {
                    self.inline(span);
                    self.titled(&words);
                    match &mut self.run {
                        Some(run) if run.end == span.start => run.end = span.end,
                        Some(_) | None => {
                            self.end_run();
                            self.run = Some(span);
                        }
                    }
                }
                Event::Code(words) => {
                    self.end_run();
                    self.inline(span);
                    self.titled(&words);
                    if self.struck == 0 && self.wiki == 0 {
                        self.found
                            .mentions
                            .extend(code_said(self.text, span, &words));
                    }
                }
                Event::SoftBreak | Event::HardBreak => {
                    self.end_run();
                    self.titled(" ");
                }
                Event::InlineMath(_)
                | Event::DisplayMath(_)
                | Event::InlineHtml(_)
                | Event::FootnoteReference(_)
                | Event::TaskListMarker(_) => {
                    self.end_run();
                    self.inline(span);
                }
                Event::Html(_) => {}
                Event::Rule => {
                    self.end_leaf();
                    if self.depth == 0 {
                        self.above = None;
                    }
                }
            }
        }
    }

    fn placed(&self, range: &Range<usize>) -> Span {
        Span::new(self.from + range.start, self.from + range.end)
    }

    fn start(&mut self, tag: Tag<'_>, span: Span) {
        match tag {
            Tag::Emphasis | Tag::Strong | Tag::Superscript | Tag::Subscript => {
                self.end_run();
                self.inline(span);
            }
            Tag::Strikethrough => {
                self.end_run();
                self.inline(span);
                self.struck += usize::from(self.is_struck(span));
            }
            Tag::Link {
                link_type,
                dest_url,
                id,
                ..
            } => {
                self.open_link(span, OpenLink::new(span, link_type, false, &dest_url, &id));
            }
            Tag::Image {
                link_type,
                dest_url,
                id,
                ..
            } => {
                self.open_link(span, OpenLink::new(span, link_type, true, &dest_url, &id));
            }
            Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::BlockQuote(_)
            | Tag::CodeBlock(_)
            | Tag::HtmlBlock
            | Tag::List(_)
            | Tag::Item
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Table(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::MetadataBlock(_) => self.start_block(tag, span),
        }
    }

    fn start_block(&mut self, tag: Tag<'_>, span: Span) {
        self.end_leaf();
        if self.depth == 0 {
            self.outermost = span;
        }
        self.depth += 1;
        match tag {
            Tag::Heading { .. } if self.depth == 1 => {
                self.is_in_heading = true;
                self.found.titles.push(String::new());
            }
            Tag::BlockQuote(_) => {
                if self.quotes == 0 {
                    self.undress_quote(span);
                }
                self.quotes += 1;
            }
            Tag::CodeBlock(kind) => {
                self.is_in_code = true;
                self.found.codes.push(CodeText {
                    span,
                    language: match kind {
                        CodeBlockKind::Fenced(language) => language.into_string(),
                        CodeBlockKind::Indented => String::new(),
                    },
                    text: String::new(),
                });
            }
            Tag::Item => {
                let words = span.of(self.text);
                let start = span.end - words.trim_start().len();
                self.items.push(Span::new(start, span.end));
                let mark = Span::new(start, start + mark_length(words.trim_start()));
                self.found.dress.push((mark, Dress::Item));
            }
            Tag::Table(_) => self.is_in_table = true,
            Tag::Heading { .. }
            | Tag::Paragraph
            | Tag::HtmlBlock
            | Tag::List(_)
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::Link { .. }
            | Tag::Image { .. }
            | Tag::MetadataBlock(_) => {}
        }
    }

    fn end(&mut self, tag: TagEnd, span: Span, events: &OffsetIter<'_>) {
        match tag {
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Superscript | TagEnd::Subscript => {
                self.end_run();
            }
            TagEnd::Strikethrough => {
                self.end_run();
                self.struck -= usize::from(self.is_struck(span));
            }
            TagEnd::Link | TagEnd::Image => {
                self.end_run();
                if let Some(open) = self.links.pop() {
                    self.wiki -= usize::from(open.is_wiki());
                    let link = open.closed(self.text, self.struck > 0, |label| {
                        let definition = events.reference_definitions().get(label)?;
                        let place = self.placed(&definition.span);
                        let known = self.definitions.entry(place.start);
                        known
                            .or_insert_with(|| WrittenTarget::defined(self.text, place))
                            .clone()
                    });
                    self.found.links.extend(link);
                }
            }
            TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::BlockQuote(_)
            | TagEnd::CodeBlock
            | TagEnd::HtmlBlock
            | TagEnd::List(_)
            | TagEnd::Item
            | TagEnd::FootnoteDefinition
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::Table
            | TagEnd::TableHead
            | TagEnd::TableRow
            | TagEnd::TableCell
            | TagEnd::MetadataBlock(_) => self.end_block(tag, span),
        }
    }

    fn end_block(&mut self, tag: TagEnd, span: Span) {
        let label = self.end_leaf();
        self.depth -= 1;
        let is_outermost = self.depth == 0;
        let kind = match tag {
            TagEnd::Paragraph if is_outermost && label == Some(span.start) => {
                // Only a label: it is no paragraph of its own.
                return;
            }
            TagEnd::Paragraph => BlockKind::Text,
            TagEnd::Heading(level) => {
                self.is_in_heading = false;
                BlockKind::Heading(level as u8)
            }
            TagEnd::BlockQuote(_) => {
                self.quotes -= 1;
                BlockKind::Quote
            }
            TagEnd::CodeBlock => {
                self.is_in_code = false;
                BlockKind::Code
            }
            TagEnd::HtmlBlock => BlockKind::Html,
            TagEnd::Item => {
                let item = self.items.pop().unwrap_or(span);
                if self.depth == 1 {
                    self.found.blocks.push(Block {
                        kind: BlockKind::Item,
                        span: item,
                    });
                }
                return;
            }
            TagEnd::List(_) => {
                if is_outermost {
                    self.above = Some(span);
                }
                return;
            }
            TagEnd::FootnoteDefinition => BlockKind::Footnote,
            TagEnd::Table => {
                self.is_in_table = false;
                self.name_table(span);
                BlockKind::Table
            }
            TagEnd::TableHead => {
                self.undress_columns(span);
                return;
            }
            TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::TableRow
            | TagEnd::TableCell
            | TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::Link
            | TagEnd::Image
            | TagEnd::MetadataBlock(_) => return,
        };
        if is_outermost {
            self.above = (!matches!(kind, BlockKind::Heading(_))).then_some(span);
            self.found.blocks.push(Block { kind, span });
        }
    }

    fn is_struck(&self, span: Span) -> bool {
        span.of(self.text).starts_with("~~")
    }

    fn open_link(&mut self, span: Span, link: OpenLink) {
        self.end_run();
        self.inline(span);
        self.wiki += usize::from(link.is_wiki());
        self.links.push(link);
    }

    /// Notes a piece of inline text.
    fn inline(&mut self, span: Span) {
        if let Some(link) = self.links.last_mut() {
            link.holds_up_to(span.end);
        }
        match &mut self.leaf {
            Some(leaf) => leaf.end = leaf.end.max(span.end),
            None => self.leaf = Some(span),
        }
    }

    fn titled(&mut self, words: &str) {
        if self.is_in_heading
            && let Some(title) = self.found.titles.last_mut()
        {
            title.push_str(words);
        }
    }

    fn end_run(&mut self) {
        if let Some(run) = self.run.take()
            && self.struck == 0
            && self.wiki == 0
        {
            mentions_of(self.text, run, &mut self.found.mentions);
        }
    }

    /// Ends the inline text of a block, and says where the label at its end begins.
    fn end_leaf(&mut self) -> Option<usize> {
        self.end_run();
        let leaf = self.leaf.take()?;
        if self.is_in_table {
            return None;
        }
        let label = label_at_end(self.text, leaf)?;
        let names = match self.items.last() {
            Some(item) => *item,
            None if label.start == leaf.start && self.depth == 1 => self.above?,
            None => self.outermost,
        };
        self.label(label, names);
        Some(label.start)
    }

    fn label(&mut self, span: Span, names: Span) {
        let end = self.ends.entry(names.end);
        let end = *end.or_insert_with(|| trimmed(self.text, Span::new(0, names.end)).end);
        self.found.dress.push((span, Dress::Other));
        self.found.labels.push(Label {
            name: span.of(self.text).trim_start_matches('^').to_owned(),
            span,
            names: Span::new(names.start, end.max(names.start)),
        });
    }

    /// Names a table by a label on the line right below its rows, which the parser takes for a row.
    fn name_table(&mut self, table: Span) {
        let text = table.of(self.text).trim_end();
        let start = text.rfind('\n').map_or(0, |end| end + 1);
        let line = Span::new(table.start + start, table.start + text.len());
        if let Some(label) = label_at_end(self.text, line)
            && label.start == line.start
        {
            self.label(label, Span::new(table.start, line.start));
        }
    }

    /// The signs at the head of each line of a quote.
    fn undress_quote(&mut self, quote: Span) {
        let mut at = quote.start;
        for line in quote.of(self.text).split_inclusive('\n') {
            let signs = line.len() - line.trim_start_matches([' ', '\t', '>']).len();
            self.found
                .dress
                .push((Span::new(at, at + signs), Dress::Other));
            at += line.len();
        }
    }

    /// The line below the `head` of a table.
    fn undress_columns(&mut self, head: Span) {
        let mut at = head.start;
        let below = self.text.get(at..).unwrap_or_default();
        for (number, line) in below.split_inclusive('\n').take(2).enumerate() {
            if number == 1 {
                let line = Span::new(at, at + line.len());
                self.found.dress.push((line, Dress::Other));
            }
            at += line.len();
        }
    }
}

/// How long the mark of an item is.
fn mark_length(item: &str) -> usize {
    let digits = item.len()
        - item
            .trim_start_matches(|sign: char| sign.is_ascii_digit())
            .len();
    digits + 1
}

/// The label that ends `leaf`: `^` and the name behind a space, or as all there is.
fn label_at_end(text: &str, leaf: Span) -> Option<Span> {
    let words = leaf.of(text).trim_end();
    let before = words.trim_end_matches(|sign: char| sign.is_ascii_alphanumeric() || sign == '-');
    let ahead = before.strip_suffix('^')?;
    let is_apart = ahead.is_empty() || ahead.ends_with(char::is_whitespace);
    (is_apart && before.len() < words.len())
        .then(|| Span::new(leaf.start + ahead.len(), leaf.start + words.len()))
}

/// `span` without the empty lines at its end.
pub(crate) fn trimmed(text: &str, span: Span) -> Span {
    let words = span.of(text).trim_end_matches([' ', '\t', '\r', '\n']);
    Span::new(span.start, span.start + words.len())
}
