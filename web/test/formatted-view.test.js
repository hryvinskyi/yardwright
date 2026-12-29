import assert from 'node:assert/strict';
import { test } from 'node:test';

import { drawn, linkClass } from '../src/formatted-view.js';

/** @typedef {import('../src/formatted.js').Block} Block */

/** A node as plain data. @typedef {{ tag: string, attributes: Readonly<Record<string, string>>, children: readonly (Node | string)[] }} Node */

/** @type {import('../src/formatted-view.js').Drawing<Node>} */
const PLAIN = {
  node: (tag, attributes, children) => ({ tag, attributes, children }),
  link: ({ href }, children) => ({ tag: 'a', attributes: { href }, children }),
};

/** @param {string} text @returns {Block} */
const paragraph = (text) => ({ kind: 'paragraph', spans: [{ kind: 'text', text }] });

/** @param {number | null} first @param {{ checked?: boolean | null, blocks: readonly Block[] }[]} items @returns {Block} */
const list = (first, items) => ({ kind: 'list', first, items: items.map(({ checked = null, blocks }) => ({ checked, blocks })) });

/** The one node of a block. @param {Block} block @returns {Node} */
function nodeOf(block) {
  const [node] = drawn([block], PLAIN);
  assert.ok(typeof node === 'object');
  return node;
}

/** @type {[number, string | undefined][]} */
const FIRST = [[0, '0'], [1, undefined], [3, '3']];

for (const [first, start] of FIRST) {
  test(`a numbered list that begins with ${first} is counted from there`, () => {
    const { tag, attributes } = nodeOf(list(first, [{ blocks: [paragraph('a')] }]));
    assert.deepEqual({ tag, start: attributes.start }, { tag: 'ol', start });
  });
}

test('an item with a box says before its words whether it is done, and one without a box says nothing', () => {
  const { children } = nodeOf(list(null, [true, false, null].map((checked) => ({ checked, blocks: [paragraph('a')] }))));
  const told = children.map((item) => {
    assert.ok(typeof item === 'object');
    const [first] = item.children;
    assert.ok(typeof first === 'object');
    return [first.tag, first.attributes.role, first.attributes['aria-label']];
  });
  assert.deepEqual(told, [['span', 'img', 'Done'], ['span', 'img', 'Not done'], ['p', undefined, undefined]]);
});

test('a list under the words of an item is inside that item', () => {
  const { children } = nodeOf(list(null, [{ blocks: [paragraph('a'), list(1, [{ blocks: [paragraph('b')] }])] }]));
  const [item] = children;
  assert.ok(typeof item === 'object' && children.length === 1);
  assert.deepEqual(item.children.map((child) => (typeof child === 'object' ? child.tag : child)), ['p', 'ol']);
});

test('the words of a link keep their marks', () => {
  const { children } = nodeOf({
    kind: 'paragraph',
    spans: [{
      kind: 'link',
      link: { href: 'https://example.com/a', outside: true },
      spans: [{ kind: 'text', text: 'the ' }, { kind: 'strong', spans: [{ kind: 'text', text: 'docs' }] }],
    }],
  });
  assert.deepEqual(children, [{
    tag: 'a',
    attributes: { href: 'https://example.com/a' },
    children: ['the ', { tag: 'strong', attributes: {}, children: ['docs'] }],
  }]);
});

/** @type {import('../src/kanban-references.js').Link} */
const TICKET = { href: '/ui/items/12', outside: false };
/** @type {import('../src/kanban-references.js').Link} */
const PAGE = { href: 'https://example.com/a', outside: true };

/** @type {[string, import('../src/kanban-references.js').Link, readonly string[], boolean][]} */
const LINKS = [
  ['a reference the server found', TICKET, ['#12'], false],
  ['an address shown as it is', PAGE, ['https://example.com/a'], false],
  ['words a person gave an address', PAGE, ['docs'], true],
];

for (const [what, link, words, named] of LINKS) {
  test(`${what} ${named ? 'stands out as a link' : 'is a link like any other'}`, () => {
    assert.equal(linkClass(link, words, [{ text: '#12', link: TICKET }]), named ? 'lnk lnk--named' : 'lnk');
  });
}
