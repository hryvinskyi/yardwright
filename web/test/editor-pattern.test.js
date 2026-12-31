// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { LONGEST_PATTERN, addressBy, patternFault } from '../src/editor-pattern.js';

const PATH = '/work/a b/R&D {line}.rs';

test('a file goes into the address as one part of it, whatever signs its path holds', () => {
  assert.equal(addressBy('myeditor://open?f={path}&l={line}', PATH, 7), 'myeditor://open?f=%2Fwork%2Fa%20b%2FR%26D%20%7Bline%7D.rs&l=7');
  assert.equal(addressBy('myeditor://file{path}:{line}?at={line}', PATH, null), 'myeditor://file/work/a%20b/R%26D%20%7Bline%7D.rs:1?at=1');
});

test('an address that the browser would open itself is no address of an editor, however its scheme is written', () => {
  for (const scheme of [
    'about', 'blob', 'data', 'file', 'filesystem', 'ftp', 'http', 'https', 'javascript', 'vbscript', 'view-source', 'ws', 'wss', 'JavaScript',
  ]) {
    assert.equal(patternFault(`${scheme}:alert({path})`), 'browser', scheme);
  }
  assert.equal(patternFault('java\tscript:alert({path})'), 'signs');
  assert.equal(patternFault(' javascript:alert({path})'), 'signs');
  assert.equal(patternFault('java\nscript:alert({path})'), 'signs');
});

test('an address says by its scheme which program opens it, and where the file goes', () => {
  const long = `myeditor://${'a'.repeat(LONGEST_PATTERN)}`;
  assert.deepEqual(
    ['my-editor+x.1://{path}', '', '{path}', '//open?f={path}', '1editor:{path}', 'myeditor://open', 'myeditor:{path}{path}', 'myeditor:ї{path}', `${long.slice(0, LONGEST_PATTERN - 6)}{path}`, `${long.slice(0, LONGEST_PATTERN - 5)}{path}`].map(patternFault),
    [null, 'scheme', 'scheme', 'scheme', 'scheme', 'path', 'path', 'signs', null, 'long'],
  );
});
