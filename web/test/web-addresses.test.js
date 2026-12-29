import assert from 'node:assert/strict';
import { test } from 'node:test';

import { withAddresses } from '../src/web-addresses.js';

/** A text on one line, its links as `<address>`. @param {string} text */
const linked = (text) => withAddresses(text)
  .map(({ text: words, link }) => {
    if (link === null) {
      return words;
    }
    assert.deepEqual(link, { href: words, outside: true });
    return `<${words}>`;
  })
  .join('');

/** @type {[string, string, string][]} */
const TYPED = [
  ['ends before what closes its sentence', 'See https://example.com/a, "https://example.com/b".', 'See <https://example.com/a>, "<https://example.com/b>".'],
  ['keeps its own brackets and gives back those around it', '(https://example.com/a_(b))', '(<https://example.com/a_(b)>)'],
  ['keeps the signs of marks', 'https://example.com/a*b*c\nmore', '<https://example.com/a*b*c>\nmore'],
  ['has its scheme in any case', 'HTTP://example.com', '<HTTP://example.com>'],
  ['is more than its scheme', 'https://. and #12', 'https://. and #12'],
];

for (const [rule, text, expected] of TYPED) {
  test(`an address in a typed text ${rule}`, () => {
    assert.equal(linked(text), expected);
  });
}
