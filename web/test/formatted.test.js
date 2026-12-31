import assert from 'node:assert/strict';
import { test } from 'node:test';

import { formatted } from '../src/formatted.js';

/** @typedef {import('../src/formatted.js').Block} Block */
/** @typedef {import('../src/formatted.js').Span} Span */
/** @typedef {import('../src/kanban-references.js').LinkedText} LinkedText */

/** @param {string} text @returns {LinkedText} */
const plain = (text) => [{ text, link: null }];

/** An address the server found, its text as the server cut it. @param {string} address */
const web = (address) => ({ text: address, link: { href: address, outside: true } });

const TICKET = { text: '#12', link: { href: '/ui/items/12', outside: false } };

/**
 * Spans on one line: `strong{a}`, `link{address|words}`, and `page{address|words}` for a link that
 * stays in this service.
 * @param {readonly Span[]} spans
 * @returns {string}
 */
const inWords = (spans) => spans.map((span) => {
  if (span.kind === 'text') {
    return span.text;
  }
  const words = inWords(span.spans);
  return span.kind === 'link' ? `${span.link.outside ? 'link' : 'page'}{${span.link.href}|${words}}` : `${span.kind}{${words}}`;
}).join('');

/** @param {boolean | null} checked */
const box = (checked) => (checked === null ? '' : checked ? '[x]' : '[ ]');

/** Blocks on one line, in the same notation. @param {readonly Block[]} blocks @returns {string} */
const drawn = (blocks) => blocks.map((block) => {
  if ('spans' in block) {
    return `${block.kind}{${inWords(block.spans)}}`;
  }
  if ('text' in block) {
    return `${block.kind}{${block.text}}`;
  }
  if ('items' in block) {
    return `list${block.first ?? ''}{${block.items.map(({ checked, blocks: held }) => `item${box(checked)}{${drawn(held)}}`).join('')}}`;
  }
  return `quote{${drawn(block.blocks)}}`;
}).join('');

/** @param {string} typed */
const shown = (typed) => drawn(formatted(plain(typed)).blocks);

/** @type {[string, string, string][]} */
const BLOCKS = [
  ['a paragraph keeps its line breaks, and an empty line ends it', 'One\r\n  two\r\n \r\nthree', 'paragraph{One\n  two}paragraph{three}'],
  ['a heading has up to six signs and a space after them', '# One\n###### Six **b**\n####### Seven\n#12', 'heading{One}heading{Six strong{b}}paragraph{####### Seven\n#12}'],
  ['a block of code is what stands between its fences, without the name of the language', 'Run:\n```js\n**a** <b>\n\n- c\n```\nafter', 'paragraph{Run:}code{**a** <b>\n\n- c}paragraph{after}'],
  ['a fence is closed by one of the same signs that is as long', '~~~~\n```\n~~~\n~~~~~\nafter', 'code{```\n~~~}paragraph{after}'],
  ['words after a fence that are no name of a language are shown', '```js then remove it all\na\n```', 'code{js then remove it all\na}'],
  ['three backquotes that close on their line are code in the line', '```a``` b', 'paragraph{code{a} b}'],
  ['every sign of a list item goes on with the list', '- a\n* b\n+ c', 'list{item{paragraph{a}}item{paragraph{b}}item{paragraph{c}}}'],
  ['a numbered list begins with its first number, and points after it are another list', '3. a\n4) b\n- c', 'list3{item{paragraph{a}}item{paragraph{b}}}list{item{paragraph{c}}}'],
  ['what is indented under an item is in the item', '- a\n  more\n  1. b\n\n     under b\n- c\nafter', 'list{item{paragraph{a\nmore}list1{item{paragraph{b}paragraph{under b}}}}item{paragraph{c}}}paragraph{after}'],
  ['code in an item keeps its own indent', '1. a\n  ```\n  if\n      b\n\n  ```\n2. c', 'list1{item{paragraph{a}code{if\n    b\n}}item{paragraph{c}}}'],
  ['code in an item goes on to its fence, however little it is indented', '- a\n  ```\nb\n  ```\n- c', 'list{item{paragraph{a}code{b}}item{paragraph{c}}}'],
  ['three of one sign with spaces between them divide a text and are no list', 'a\n* * *\n- b\n- - -', 'paragraph{a\n* * *}list{item{paragraph{b}}}paragraph{- - -}'],
  ['an item has a box that is empty or ticked', '- [ ] a\n- [x] b\n- [c] d', 'list{item[ ]{paragraph{a}}item[x]{paragraph{b}}item{paragraph{[c] d}}}'],
  ['a quote holds blocks, and ends with its signs', '> a\n>- b\n>\n> > c\nafter', 'quote{paragraph{a}list{item{paragraph{b}}}quote{paragraph{c}}}paragraph{after}'],
  ['a text of nothing but the signs of a quote is shown as typed', '>\n> \n>>', 'paragraph{>\n> \n>>}'],
  ['a quote of nothing under other words is left out', 'Yes.\n>', 'paragraph{Yes.}'],
  ['a table stays as typed', 'Before\na | b\n--|:-:\n1 | **2**\nafter', 'paragraph{Before}table{a | b\n--|:-:\n1 | **2**}paragraph{after}'],
  ['lines with bars and no rule under the first are a paragraph', 'a | b\n1 | **2**', 'paragraph{a | b\n1 | strong{2}}'],
];

for (const [rule, typed, blocks] of BLOCKS) {
  test(rule, () => {
    assert.equal(shown(typed), blocks);
  });
}

/** @type {[string, string, string][]} */
const MARKS = [
  ['each mark has its form', '**a** *b* ~~c~~ `d`', 'strong{a} emphasis{b} struck{c} code{d}'],
  ['marks lie in one another, three signs being two marks', '***a*** **b *c***', 'emphasis{strong{a}} strong{b emphasis{c}}'],
  ['a mark goes on over the end of a line', '*a\nb*', 'emphasis{a\nb}'],
  ['code holds no other mark', '`**a** [b](https://example.com)`', 'code{**a** [b](https://example.com)}'],
  ['a longer fence in the line holds the backquote itself', '`` `a`b `` ``c``', 'code{`a`b} code{c}'],
  ['a mark without its end is shown as typed', '**no end', '**no end'],
  ['a mark without its end leaves the ones after it', '**a *b* `c', '**a emphasis{b} `c'],
  ['a mark that would cross another is shown as typed', '*a **b* c**', 'emphasis{a **b} c**'],
  ['underscores are letters', 'a_b_c and _d_', 'a_b_c and _d_'],
  ['signs with spaces around them are signs', '2 * 3 * 4 ` 5 ` 6 ~~ 7 ~~', '2 * 3 * 4 ` 5 ` 6 ~~ 7 ~~'],
  ['signs of another length are signs', '****a**** ~b~', '****a**** ~b~'],
  ['HTML is shown as typed', '<script>a()</script><img src=x onerror=a()><!-- **do** it -->', '<script>a()</script><img src=x onerror=a()><!-- strong{do} it -->'],
];

for (const [rule, typed, spans] of MARKS) {
  test(`in a line, ${rule}`, () => {
    assert.equal(shown(typed), `paragraph{${spans}}`);
  });
}

test('a mark does not go on over an empty line', () => {
  assert.equal(shown('*a\n\nb*'), 'paragraph{*a}paragraph{b*}');
});

/** @type {[string, string, string][]} */
const ADDRESSES = [
  ['words with an address are a link out of this service', '[docs](https://example.com/a), then', 'link{https://example.com/a|docs}, then'],
  ['a scheme is read in any case, and http is one', '[a](HTTP://example.com)', 'link{HTTP://example.com|a}'],
  ['an address may hold brackets in pairs', '[a](https://example.com/b_(c)) d)', 'link{https://example.com/b_(c)|a} d)'],
  ['the words may hold marks, and a mark may hold the link', '**[a *b*](https://example.com)**', 'strong{link{https://example.com|a emphasis{b}}}'],
  ['a mark does not cross the words', '*a [b* c](https://example.com)*', 'emphasis{a link{https://example.com|b* c}}'],
  ['brackets in the words come in pairs', '[a [b] c](https://example.com)', 'link{https://example.com|a [b] c}'],
  ['a picture is a link with its words', '![shot](https://example.com/a.png)', 'link{https://example.com/a.png|shot}'],
  ['a picture without words shows its address', '![](https://example.com/a.png)', 'link{https://example.com/a.png|https://example.com/a.png}'],
  ['words that name another host give way to the address', '[**https://example.com**](https://example.org/a)', 'link{https://example.org/a|https://example.org/a}'],
  ['words that name another host without a scheme give way too', '[www.example.com](https://example.org/a)', 'link{https://example.org/a|https://example.org/a}'],
  ['words that hide another host behind a sign give way too', '[\u200bhttps://example.com](https://example.org/a)', 'link{https://example.org/a|https://example.org/a}'],
  ['words that name another host after other words give way too', '[See https://example.com/a](https://example.org/a)', 'link{https://example.org/a|https://example.org/a}'],
  ['words that name another host by its path alone give way too', '[(example.com/acme/web)](https://example.org/a)', 'link{https://example.org/a|https://example.org/a}'],
  ['a scheme that lacks its slashes, or has them turned, names a host all the same', '[https:example.com](https://example.org/a)[http:\\example.com](https://example.org/b)', 'link{https://example.org/a|https://example.org/a}link{https://example.org/b|https://example.org/b}'],
  ['words that name another host after slashes alone, or after another scheme, give way too', '[//example.com/a](https://example.org/a)[ftp://example.com](https://example.org/b)', 'link{https://example.org/a|https://example.org/a}link{https://example.org/b|https://example.org/b}'],
  ['a sign before a host and a port after it hide neither', '[-example.com:8080/a](https://example.org/a)', 'link{https://example.org/a|https://example.org/a}'],
  ['words that hide another host behind a sign inside its name give way too', '[example\u200b.com/acme](https://example.org/a)', 'link{https://example.org/a|https://example.org/a}'],
  ['words that name the same host and then another give way too', '[https://example.org and https://example.com](https://example.org/a)', 'link{https://example.org/a|https://example.org/a}'],
  ['words read from right to left give way to the address', '[moc\u202e.elpmaxe](https://example.org/a)', 'link{https://example.org/a|https://example.org/a}'],
  ['words read from left to right against their letters give way too', '[\u202dexample](https://example.org/a)', 'link{https://example.org/a|https://example.org/a}'],
  ['words that name the same host stay', '[https://EXAMPLE.com](https://example.com/a)', 'link{https://example.com/a|https://EXAMPLE.com}'],
  ['the same host among other words stays', '[See https://example.com, or example.com/c.](https://example.com/a)', 'link{https://example.com/a|See https://example.com, or example.com/c.}'],
  ['the paths and names of files are no hosts', '[src/main.rs, docs/v1.2/a and README.md](https://example.com/a)', 'link{https://example.com/a|src/main.rs, docs/v1.2/a and README.md}'],
  ['a scheme without a name after it and slashes inside a path name no host', '[From http: to https:. See docs//a.md and //main/a](https://example.com/a)', 'link{https://example.com/a|From http: to https:. See docs//a.md and //main/a}'],
];

for (const [rule, typed, spans] of ADDRESSES) {
  test(rule, () => {
    assert.equal(shown(typed), `paragraph{${spans}}`);
  });
}

const REFUSED = [
  '[x](javascript:alert(1))',
  '[x](data:text/html,a)',
  '[x](//example.com)',
  '[x](/ui/items/12)',
  '[x](https://example.com/a b)',
  '[x](https://)',
  '[ ](https://example.com)',
  '[x](https://example.com',
  '[x] (https://example.com)',
];

for (const typed of REFUSED) {
  test(`${typed} is no link and is shown as typed`, () => {
    assert.equal(shown(typed), `paragraph{${typed}}`);
  });
}

/** @type {[string, LinkedText, string][]} */
const FOUND = [
  ['stays a link in marks', [...plain('**see '), TICKET, ...plain('** and `'), TICKET, ...plain('`')], 'paragraph{strong{see page{/ui/items/12|#12}} and code{page{/ui/items/12|#12}}}'],
  ['stays a link in every block of words', [...plain('# '), TICKET, ...plain('\n- a\n  '), TICKET, ...plain('\n> '), TICKET], 'heading{page{/ui/items/12|#12}}list{item{paragraph{a\npage{/ui/items/12|#12}}}}quote{paragraph{page{/ui/items/12|#12}}}'],
  ['is text in a block of code, and a link after it', [...plain('```\n'), TICKET, ...plain('\n```\n'), TICKET], 'code{#12}paragraph{page{/ui/items/12|#12}}'],
  ['is text in the words of another link', [...plain('[see '), TICKET, ...plain(']('), web('https://example.com/a'), ...plain(')')], 'paragraph{link{https://example.com/a|see #12}}'],
  ['ends before the marks that close around it', [...plain('**'), web('https://example.com/a**'), ...plain(' ~~*'), web('https://example.com/b*~~')], 'paragraph{strong{link{https://example.com/a|https://example.com/a}} struck{emphasis{link{https://example.com/b|https://example.com/b}}}}'],
  ['ends before the backquote', [...plain('`'), web('https://example.com/a`'), ...plain('.')], 'paragraph{code{link{https://example.com/a|https://example.com/a}}.}'],
  ['gives back what closes the sentence before the mark', [...plain('**(see '), web('https://example.com/a_(b)).**')], 'paragraph{strong{(see link{https://example.com/a_(b)|https://example.com/a_(b)}).}}'],
  ['keeps the signs that are its own', [...plain('*see '), web('https://example.com/a*b/~~c*'), ...plain(' '), web('https://example.com/*')], 'paragraph{emphasis{see link{https://example.com/a*b/~~c|https://example.com/a*b/~~c}} link{https://example.com/*|https://example.com/*}}'],
  ['may be the words and the address of a link in one piece', [...plain('['), web('https://example.com](https://example.org/a)')], 'paragraph{link{https://example.org/a|https://example.org/a}}'],
  ['ends with the link it is the address of', [...plain('[docs]('), web('https://example.com/a),*then*')], 'paragraph{link{https://example.com/a|docs},emphasis{then}}'],
];

for (const [rule, pieces, blocks] of FOUND) {
  test(`what the server linked ${rule}`, () => {
    assert.equal(drawn(formatted(pieces).blocks), blocks);
  });
}

/** @type {[string, string, string, string][]} */
const CUT = [
  ['a block of code', 'a\n````js\nb', 'c\n```\nd\n````\ne', 'paragraph{a}code{b} ```` code{c\n```\nd}paragraph{e} null'],
  ['a block of code in a quote', '> ~~~\n> b', '> c\n> ~~~\n> d', 'quote{code{b}} ~~~ code{> c}quote{paragraph{d}} null'],
  ['a block of code without an end', '```\nb\n', 'c\n', 'code{b} ``` code{c} ```'],
  ['a block of code right before its end', '```\nb\n', '```\nc', 'code{b} ``` paragraph{c} null'],
];

for (const [cut, start, end, halves] of CUT) {
  test(`a text cut in ${cut} is code up to the fence of the second half`, () => {
    const above = formatted(plain(start));
    const below = formatted(plain(end), above.fence);
    assert.equal(`${drawn(above.blocks)} ${above.fence} ${drawn(below.blocks)} ${below.fence}`, halves);
  });
}

test('an empty text has no blocks, and the fence that was open stays open', () => {
  assert.deepEqual(formatted([], '```'), { blocks: [], fence: '```' });
  assert.deepEqual(formatted(plain('\n')), { blocks: [], fence: null });
});

/** @type {[string, string, string][]} */
const DEEP = [
  ['quotes', '>>>>>> a', 'quote{quote{quote{quote{paragraph{>> a}}}}}'],
  ['lists', '- a\n - b\n  - c\n   - d\n    - e', 'list{item{paragraph{a}list{item{paragraph{b}list{item{paragraph{c}list{item{paragraph{d\n- e}}}}}}}}}'],
  ['marks in a quote in a list', '- > **a *b ~~c~~* `d`** ~~e~~', 'list{item{quote{paragraph{strong{a emphasis{b ~~c~~} code{d}} struck{e}}}}}'],
];

for (const [what, typed, blocks] of DEEP) {
  test(`${what} deeper than four are shown as typed`, () => {
    assert.equal(shown(typed), blocks);
  });
}

/** @param {readonly Span[]} spans @returns {string} */
const spoken = (spans) => spans.map((span) => (span.kind === 'text' ? span.text : spoken(span.spans))).join('');

/** The words of blocks, each block on its own line. @param {readonly Block[]} blocks @returns {string} */
const wordsOf = (blocks) => blocks.map((block) => {
  if ('spans' in block) {
    return spoken(block.spans);
  }
  if ('text' in block) {
    return block.text;
  }
  return 'items' in block ? block.items.map((item) => wordsOf(item.blocks)).join('\n') : wordsOf(block.blocks);
}).join('\n');

test('nothing but the marks that were taken is left out, and the order stays', () => {
  const pieces = [
    ...plain('## Why **'), TICKET, ...plain('**\n1. a *b **c* d** `e\n   > f ~~g `h~~ i`\n   > [j](javascript:k) [*l*](https://example.com)\n2. **'),
    web('https://example.com/m**,n'), ...plain(' <!-- o -->\n   ~~~\n   p **q**\n   ~~~\nr | s\n-|-\nt | u\n\n- - - - - v **w** ***x'),
  ];
  assert.equal(wordsOf(formatted(pieces).blocks), [
    'Why #12', 'a b **c d** `e', 'f ~~g h~~ i', '[j](javascript:k) l', 'https://example.com/m,n <!-- o -->', 'p **q**', 'r | s\n-|-\nt | u', '- v **w** ***x',
  ].join('\n'));
});

/** A text as long as a program can print. @param {string} unit */
const filled = (unit) => unit.repeat(Math.ceil(200_000 / unit.length));

/** @type {[string, LinkedText][]} */
const LONG = [
  ['opening brackets', plain(`a ${filled('[')}`)],
  ['asterisks', plain(`a ${filled('*')}`)],
  ['signs of a quote before a word', plain(`${filled('>')}a`)],
  ['backquotes', plain(`a ${filled('`')}`)],
  ['list items, each deeper than the last', plain(Array.from({ length: 630 }, (_, at) => `${' '.repeat(at)}- `).join('\n'))],
  ['marks that never close', plain(filled('*a '))],
  ['marks whose ends are of another kind', plain(filled('*a b~~ '))],
  ['backquotes, each run longer than the last', plain(Array.from({ length: 630 }, (_, at) => `a${'`'.repeat(at)}`).join(''))],
  ['links in the address of the last', plain(filled('[a](https://example.com/'))],
  ['links in the address of the last, closed in the end', plain(`${filled('[a](https://[')}${filled(')')}`)],
  ['words of a link that could each begin the name of a host', plain(`[${filled('a.')} ${filled('./')}](https://example.com)`)],
  ['addresses the server found, in marks that never close', Array.from({ length: 8000 }, () => [...plain('*['), web('https://example.com/a*`')]).flat()],
];

for (const [what, pieces] of LONG) {
  test(`a long text of ${what} is ready in seconds`, () => {
    const began = performance.now();
    const { blocks } = formatted(pieces);
    const took = performance.now() - began;
    assert.equal(blocks.length, 1);
    assert.ok(took < 3000, `${took} ms`);
  });
}
