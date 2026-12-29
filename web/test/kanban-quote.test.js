import assert from 'node:assert/strict';
import { test } from 'node:test';

import { withQuote } from '../src/kanban-quote.js';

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
