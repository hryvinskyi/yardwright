import assert from 'node:assert/strict';
import { test } from 'node:test';

import { byDirectory, filesLike, foldedAtFirst, foldsWith, parseChanges } from '../src/kanban-changes.js';
import { ContractError } from '../src/shape.js';

/** @param {string} path @param {Partial<import('../src/kanban-changes.js').ChangedFile>} [over] @returns {import('../src/kanban-changes.js').ChangedFile} */
const file = (path, over = {}) => ({ path, from: null, kind: 'changed', added: 1, removed: 0, patch: { kind: 'text', text: '' }, ...over });

test('what a run changed is read with the lines of each file, or why it has none', () => {
  const tally = { files: 3, added: 5, removed: 1 };
  const read = parseChanges({
    changes: {
      base: 'b45e',
      head: '4ead',
      files: [
        { path: 'src/fees.rs', from: 'src/late.rs', kind: 'changed', added: 2, removed: 1, patch: { text: '@@ -1 +1 @@' } },
        { path: 'logo.png', kind: 'added', added: 0, removed: 0, patch: 'binary' },
        { path: 'big.lock', kind: 'changed', added: 3, removed: 0, patch: 'left_out' },
      ],
      tally,
    },
  });
  assert.deepEqual(read, {
    base: 'b45e',
    head: '4ead',
    files: [
      file('src/fees.rs', { from: 'src/late.rs', added: 2, removed: 1, patch: { kind: 'text', text: '@@ -1 +1 @@' } }),
      file('logo.png', { kind: 'added', added: 0, patch: { kind: 'binary' } }),
      file('big.lock', { added: 3, patch: { kind: 'left_out' } }),
    ],
    tally,
  });
  assert.equal(parseChanges({ changes: null }), null, 'nothing is kept of it');
  assert.throws(() => parseChanges({ changes: { base: 'b45e', head: '4ead', files: [{ path: 'a', kind: 'eaten' }], tally } }), ContractError);
});

test('a file is found by the words of its path, whatever their case and order', () => {
  const files = [file('src/billing/Fees.rs'), file('src/orders/fees.rs'), file('README.md')];
  assert.deepEqual(filesLike(files, 'fees BILL').map(({ path }) => path), ['src/billing/Fees.rs']);
  assert.equal(filesLike(files, '  ').length, 3);
});

test('files stand under their directories, those of the top without one', () => {
  const directories = byDirectory([file('README.md'), file('src/a.rs'), file('src/deep/b.rs'), file('src/c.rs')]);
  assert.deepEqual([...directories].map(([name, inside]) => [name, inside.map((one) => one.name)]), [
    ['', ['README.md']],
    ['src', ['a.rs', 'c.rs']],
    ['src/deep', ['b.rs']],
  ]);
});

test('a file with very many lines is folded at first, and so is one after very many lines of others', () => {
  const some = Array.from({ length: 7 }, (_, at) => file(`src/${at}.rs`, { added: 700, removed: 100 }));
  assert.deepEqual([...foldedAtFirst([file('big.lock', { added: 801 }), ...some, file('small.rs')])], ['big.lock', 'src/6.rs']);
});

test('a file that is there already is not folded or opened by what the run changes later', () => {
  const [small, big] = [file('small.rs'), file('big.lock', { added: 801 })];
  const known = foldsWith(new Map([['mine.rs', true]]), [small, big]);
  assert.deepEqual([...known], [['mine.rs', true], ['small.rs', false], ['big.lock', true]]);
  assert.equal(foldsWith(known, [file('small.rs', { added: 900 }), file('big.lock')]), known);
  const grown = foldsWith(known, [file('small.rs', { added: 900 }), file('new.lock', { added: 900 })]);
  assert.deepEqual([grown.get('small.rs'), grown.get('new.lock')], [false, true]);
});
