// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { likeAddress, openFirstForm } from '../src/kanban-first-form.js';
import { harness, settle, shown } from './kanban-harness.js';
import { RUN, alice, bob, card, claim, item, itemRun, standing } from './kanban-sample.js';

const ended = item({ runs: [itemRun({ standing: standing({ state: 'stopped' }) })] });

/**
 * The board of a page opened to have another run started like one, once it and the item are read.
 * @param {import('../src/kanban-cards.js').Card} on
 * @param {import('../src/kanban-item.js').Item} [read]
 */
async function opened(on, read = ended) {
  const all = harness({ href: `https://yw.example.com${likeAddress(7, RUN)}` });
  openFirstForm(all.kanban, { href: () => all.bar.href, replace: (path) => { all.bar.href = new URL(path, all.bar.href).href; } });
  all.kanban.refresh();
  all.boards.shift()?.(shown([on]));
  await settle();
  const before = all.kanban.state().asked;
  all.items.shift()?.answer({ kind: 'ok', value: read });
  await settle();
  const { asked, said } = all.kanban.state();
  return { before, asked, said, href: all.bar.href };
}

test('a page opened for another run like one shows its form over the item once both are read, and its address asks no more', async () => {
  const { before, asked, said, href } = await opened(card());
  assert.equal(before, null, 'the form reads what the run was started with');
  assert.deepEqual([asked?.ask, asked?.id, asked?.pick], ['claim', 7, `like ${RUN}`]);
  assert.deepEqual([said, href], ['', 'https://yw.example.com/ui/kanban/items/7']);
});

/** @type {[string, import('../src/kanban-cards.js').Card, import('../src/kanban-item.js').Item, RegExp][]} */
const NOT_FREE = [
  ['somebody holds the item', card({ column: 'working', claim: claim({ holder: bob, mine: false }) }), ended, /^bob holds #7/],
  ['the person holds it themselves', card({ column: 'working', claim: claim({ holder: alice }) }), ended, /^You hold #7/],
  ['the item is completed', card({ column: 'history', done: { by: bob, at: new Date('2026-03-01T10:00:00Z') } }), ended, /^#7 is completed/],
  ['the item does not know the run', card(), item(), /^No run of yours/],
];

for (const [what, on, read, why] of NOT_FREE) {
  test(`no form is shown when ${what}, and the page says so`, async () => {
    const { asked, said } = await opened(on, read);
    assert.equal(asked, null);
    assert.match(said, why);
  });
}
