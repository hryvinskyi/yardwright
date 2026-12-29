import assert from 'node:assert/strict';
import { test } from 'node:test';

import { MOST_BYTES, NOTHING_CHOSEN, flawOfPicture, pastedFiles, sizeText, withPicked } from '../src/kanban-attaching.js';

/** @param {string} name @param {number} [size] @returns {import('../src/kanban-attaching.js').Picked} */
const picked = (name, size = 3) => ({ name, content: /** @type {Blob} */ ({ size }) });

let keys = 0;
const newKey = () => {
  keys += 1;
  return `k${keys}`;
};

test('a file that cannot go is left out by name, and the rest are chosen', () => {
  const { files, leftOut } = withPicked(
    NOTHING_CHOSEN,
    [picked('film.mov', MOST_BYTES + 1), picked('whole.bin', MOST_BYTES), picked('empty.txt', 0), picked('shot.png')],
    { newKey, most: 10 },
  );
  assert.deepEqual(files.map(({ name, standing }) => [name, standing]), [['whole.bin', 'waits'], ['shot.png', 'waits']]);
  assert.equal(leftOut, 'film.mov is larger than 10 MB. empty.txt is empty.');
});

test('a place takes files up to its number, counting those chosen before', () => {
  const rules = { newKey, most: 2 };
  const one = withPicked(NOTHING_CHOSEN, [picked('a.png')], rules);
  const { files, leftOut } = withPicked(one, [picked('b.png'), picked('c.png'), picked('d.png')], rules);
  assert.deepEqual(files.map(({ name }) => name), ['a.png', 'b.png']);
  assert.equal(leftOut, '2 files are the most here, so c.png, d.png stayed out.');
});

test('a picture is one of the kinds an agent is shown; where the browser names no kind, the server looks', () => {
  const kinds = ['image/png', 'image/jpeg', 'image/gif', 'image/webp', '', 'image/svg+xml'];
  /** @param {string} type @param {string} [content] */
  const flaw = (type, content = 'x') => flawOfPicture({ name: 'cart', content: new Blob([content], { type }) });
  assert.deepEqual(kinds.map((type) => flaw(type)), [null, null, null, null, null, 'is no PNG, JPEG, GIF or WebP']);
  assert.equal(flaw('image/png', ''), 'is empty');
});

/** @type {[number, string][]} */
const SIZES = [
  [1, '1 byte'],
  [1023, '1023 bytes'],
  [1024, '1 KB'],
  [1024 * 1024 - 1, '1023 KB'],
  [1024 * 1024, '1 MB'],
  [1.55 * 1024 * 1024, '1.5 MB'],
];

for (const [bytes, words] of SIZES) {
  test(`${bytes} bytes read as ${words}`, () => {
    assert.equal(sizeText(bytes), words);
  });
}

const AT = new Date(2026, 2, 1, 9, 5, 7);

/** @param {string} name @param {string} [type] */
const copied = (name, type = 'image/png') => new File(['x'], name, { type });

/** @type {[string, { text: string, files: File[] }, string[]][]} */
const PASTES = [
  ['a picture without a name is named by the time', { text: '', files: [copied('image.png')] }, ['pasted-09-05-07.png']],
  ['its ending follows what it is', { text: '', files: [copied('', 'image/jpeg')] }, ['pasted-09-05-07.jpg']],
  ['several get a name each', { text: '', files: [copied('image.png'), copied('image.png')] }, ['pasted-09-05-07.png', 'pasted-09-05-07-2.png']],
  ['files copied in a file manager keep their names, which come as text', { text: 'a.png\nb.csv', files: [copied('a.png'), copied('b.csv', 'text/csv')] }, ['a.png', 'b.csv']],
  ['their text may be their paths', { text: '/home/alice/a.png', files: [copied('a.png')] }, ['a.png']],
  ['a part of a sheet means its text, though a picture of it comes along', { text: '8812\t49.00', files: [copied('image.png')] }, []],
];

for (const [what, pasted, names] of PASTES) {
  test(`pasted: ${what}`, () => {
    assert.deepEqual(pastedFiles(pasted, AT).map(({ name }) => name), names);
  });
}
