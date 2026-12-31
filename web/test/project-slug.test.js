// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { slugOf } from '../src/project-slug.js';

for (const [name, slug, why] of /** @type {const} */ ([
  ['Gadgets shop', 'gadgets-shop', 'words'],
  ['  Bob’s  Gadgets & Co. (2027) ', 'bobs-gadgets-co-2027', 'signs between them'],
  ['Café Zürich', 'cafe-zurich', 'letters with a mark over them'],
  ['Крамниця', '', 'letters it cannot be written in'],
  ['Крамниця Acme', '', 'only some of its letters'],
  ['٣ shops', '', 'digits of another script'],
  ['!!!', '', 'no letter at all'],
  ['The gadgets of the whole wide world', 'the-gadgets-of-the-whole-wide-wo', 'more than it may have'],
  ['The gadgets of the whole world 2 go', 'the-gadgets-of-the-whole-world-2', 'cut at a space'],
])) {
  test(`a project is proposed a slug of its name, or none: ${why}`, () => {
    assert.equal(slugOf(name), slug);
  });
}
