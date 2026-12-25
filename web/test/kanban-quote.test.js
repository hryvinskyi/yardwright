import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parts, plainText, withQuote } from '../src/kanban-quote.js';

/** @param {string} words @returns {import('../src/kanban-references.js').LinkedText} */
const plain = (words) => [{ text: words, link: null }];

test('a quote goes under what is typed already, and the next words go under the quote', () => {
  const quote = '> Half up?\n>\n> Or even?\n\n';
  assert.deepEqual(withQuote('', 'Half up?\n\nOr even?'), { text: quote, caret: quote.length });

  const { text, caret } = withQuote('Two things.\n', 'Half up?');
  assert.equal(text, 'Two things.\n\n> Half up?\n\n');
  assert.equal(caret, text.length);
});

test('a long comment is quoted in part, so that an answer has room under it', () => {
  const { text } = withQuote('', `${'🙂'.repeat(600)}\n${'b'.repeat(1400)}`);
  assert.equal(Array.from(text.trimEnd()).length, 1000);
  assert.ok(text.startsWith(`> ${'🙂'.repeat(600)}\n> b`), 'no character is cut in two');
  assert.ok(text.endsWith('b…\n\n'), text.slice(-9));
});

test('the lines that quote are told from the writer’s own, and a reference in either stays a link', () => {
  const link = { href: '/ui/kanban/items/7', outside: false };
  const text = [
    { text: '> Is it ', link: null },
    { text: '#7', link },
    { text: '?\r\n>\n>or <b>#8</b>\n\nIt is ', link: null },
    { text: '#7', link },
    { text: '.\n5 > 4', link: null },
  ];
  assert.deepEqual(parts(text), [
    { quote: true, text: [{ text: 'Is it ', link: null }, { text: '#7', link }, { text: '?\n\nor <b>#8</b>', link: null }] },
    { quote: false, text: [{ text: 'It is ', link: null }, { text: '#7', link }, { text: '.\n5 > 4', link: null }] },
  ]);
});

test('a comment of nothing but the marks of a quote is shown as it was written', () => {
  assert.deepEqual(parts(plain('>\n> \n>')), [{ quote: false, text: plain('>\n> \n>') }]);
  assert.deepEqual(parts(plain('Yes.\n>')), [{ quote: false, text: plain('Yes.') }]);
});

test('a comment that quotes nothing is one part, and what is quoted of it is all of it', () => {
  const text = [...plain('See '), { text: '#7', link: { href: '/ui/kanban/items/7', outside: false } }, ...plain('.\n\nThen close it.')];
  assert.deepEqual(parts(text), [{ quote: false, text }]);
  assert.equal(plainText(text), 'See #7.\n\nThen close it.');
});
