import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { settle, showing, shown, stored } from './kanban-harness.js';
import { card } from './kanban-sample.js';

/** @typedef {import('../src/kanban-gateway.js').ChangeOutcome} ChangeOutcome */

const NOTE = { id: 7, label: 'widgets#7' };

/** @param {string[]} names */
const picked = (...names) => names.map((name) => ({ name, content: new Blob(['x']) }));

/** @param {string} message @returns {ChangeOutcome} */
const refused = (message) => ({ kind: 'refused', code: 'files_full', message, details: {} });

/** A comment as its form is filled. @param {string} text */
const saying = (text) => filledWith([['text', text]]);

/**
 * A board with one item, whose reads are answered as they come.
 * @param {Parameters<typeof showing>[1]} [given]
 */
async function withItem(given) {
  const all = await showing([card({ id: 7 })], given);
  /** Answers the reads under way, until nothing asks for more. */
  const readBack = async () => {
    await settle();
    for (let answer = all.boards.shift(); answer !== undefined; answer = all.boards.shift()) {
      answer(shown([card({ id: 7 }), card({ id: 8 })]));
      await settle();
    }
  };
  /** @param {string} text */
  const comment = async (text) => {
    all.kanban.keep('note', 7, [['text', text]]);
    const sending = all.kanban.send('note', NOTE, saying(text), []);
    await readBack();
    return sending;
  };
  const chosen = () => all.kanban.attaching('note', 7).choice.files.map(({ name, standing }) => `${name} ${standing}`);
  const own = (id = 7) => all.kanban.attachingTo(id).choice.files.map(({ name, standing }) => `${name} ${standing}`);
  return { ...all, readBack, comment, chosen, own };
}

test('a comment goes once the server has its files, and names them', async () => {
  const { kanban, uploaded, sent, comment, chosen } = await withItem();
  kanban.attaching('note', 7).add(picked('a.png', 'b.csv'));
  assert.equal(uploaded.length, 0, 'a file waits for its comment');

  assert.equal((await comment('Look')).kind, 'done');
  assert.deepEqual(uploaded, [
    { item: 7, name: 'a.png', key: '1', draft: true },
    { item: 7, name: 'b.csv', key: '2', draft: true },
  ]);
  assert.deepEqual(sent, [{ method: 'POST', path: '/items/7/notes', body: { text: 'Look', files: [101, 102], key: '3' } }]);
  assert.deepEqual(chosen(), [], 'the next comment starts without them');
});

test('a file that does not arrive keeps its comment back, and only what is missing goes again', async () => {
  let full = true;
  const { kanban, uploaded, sent, comment, chosen } = await withItem({
    upload: (to) => (full && to.name === 'b.csv' ? refused('The project has no room.') : stored(to)),
  });
  kanban.attaching('note', 7).add(picked('a.png', 'b.csv', 'c.txt'));
  const answer = await comment('Look');
  assert.equal(answer.kind === 'refused' && answer.why, 'b.csv did not reach the server, so nothing is sent.');
  assert.deepEqual(sent, []);
  assert.deepEqual(chosen(), ['a.png sent', 'b.csv refused', 'c.txt waits']);
  assert.deepEqual(kanban.draft('note', 7), [['text', 'Look']]);

  full = false;
  uploaded.length = 0;
  assert.equal((await comment('Look')).kind, 'done');
  assert.deepEqual(uploaded.map(({ name }) => name), ['b.csv', 'c.txt']);
  assert.equal(sent.length, 1);
});

test('a file whose answer was lost goes again under the same key', async () => {
  let lost = true;
  const { kanban, uploaded, comment } = await withItem({
    upload: (to) => (lost ? { kind: 'unknown' } : stored(to)),
  });
  kanban.attaching('note', 7).add(picked('a.png'));
  await comment('Look');
  lost = false;
  await comment('Look');
  assert.deepEqual(uploaded.map(({ key }) => key), ['1', '1']);
});

test('every file the server keeps no longer for the comment goes again as a new one, at once', async () => {
  const { kanban, uploaded, comment, chosen } = await withItem({
    change: { kind: 'refused', code: 'file_gone', message: 'Gone.', details: { files: [101, 103] } },
  });
  kanban.attaching('note', 7).add(picked('a.png', 'b.csv', 'c.txt'));
  await comment('Look');
  assert.deepEqual(chosen(), ['a.png waits', 'b.csv sent', 'c.txt waits']);
  uploaded.length = 0;
  await comment('Look');
  assert.deepEqual(uploaded.map(({ name, key }) => [name, ['1', '2', '3'].includes(key)]), [['a.png', false], ['c.txt', false]]);
});

test('a comment sent again as it was goes under the same key until it is there, and another one under its own', async () => {
  let lost = true;
  const { sent, comment } = await withItem({ change: () => (lost ? { kind: 'unknown' } : { kind: 'ok', body: {} }) });
  await comment('Look');
  await comment('Look');
  await comment('Look twice');
  lost = false;
  await comment('Look twice');
  await comment('Look twice');
  const keys = sent.map(({ body }) => body?.key);
  assert.deepEqual(keys, ['1', '1', '2', '2', '3']);
});

test('a file taken out of a comment goes off the server too, unless a comment has it by now', async () => {
  const { kanban, sent, comment, chosen } = await withItem({
    upload: (to) => (to.name === 'b.csv' ? refused('No room.') : stored(to)),
  });
  kanban.attaching('note', 7).add(picked('a.png', 'b.csv'));
  await comment('Look');
  kanban.attaching('note', 7).take('1');
  kanban.attaching('note', 7).take('2');
  assert.deepEqual(sent, [{ method: 'DELETE', path: '/items/7/files/101?draft=true' }]);
  assert.deepEqual(chosen(), []);
});

test('files added to an item go at once; one that is refused holds no other back and can be sent again', async () => {
  let full = true;
  const { kanban, uploaded, own, readBack } = await withItem({
    upload: (to) => (full && to.name === 'a.png' ? refused('The project has no room.') : stored(to)),
  });
  kanban.attachingTo(7).add(picked('a.png', 'b.csv'));
  await readBack();
  assert.deepEqual(uploaded.map(({ name, draft }) => [name, draft]), [['a.png', false], ['b.csv', false]]);
  assert.deepEqual(own(), ['a.png refused'], 'the item shows the one that arrived');
  assert.equal(kanban.state().said, '#7: a.png was not added. The project has no room.');

  full = false;
  kanban.attachingTo(7).again();
  await readBack();
  assert.deepEqual(own(), []);
  assert.equal(kanban.state().said, 'a.png is added to #7.');
});

test('a file added while another is on its way goes after it', async () => {
  /** @type {((answer: ChangeOutcome) => void)[]} */
  const answers = [];
  const { kanban, uploaded, own, readBack } = await withItem({
    upload: () => new Promise((resolve) => answers.push(resolve)),
  });
  kanban.attachingTo(7).add(picked('a.png'));
  kanban.attachingTo(7).add(picked('b.csv'));
  await settle();
  assert.deepEqual(uploaded.map(({ name }) => name), ['a.png']);
  answers.shift()?.(stored({ item: 7, name: 'a.png', key: '1', draft: false }));
  await settle();
  assert.deepEqual(uploaded.map(({ name }) => name), ['a.png', 'b.csv']);
  answers.shift()?.(stored({ item: 7, name: 'b.csv', key: '2', draft: false }));
  await readBack();
  assert.deepEqual(own(), []);
});

/** The form of a new item, filled and sent. @param {Awaited<ReturnType<typeof withItem>>} all */
function create({ kanban }) {
  kanban.keep('new', null, [['title', 'Export orders']]);
  kanban.attaching('new', null).add(picked('a.png', 'b.csv'));
  return kanban.send('new', null, filledWith([['title', 'Export orders'], ['priority', '2']]), []);
}

/** @type {ChangeOutcome} */
const CREATED = { kind: 'ok', body: { item: { id: 8 }, created: true } };

test('the files of a new item go to it once it is created, and those that did not arrive wait there', async () => {
  const all = await withItem({
    change: CREATED,
    upload: (to) => (to.name === 'b.csv' ? refused('The project has no room.') : stored(to)),
  });
  const { kanban, uploaded, own, readBack } = all;
  const sending = create(all);
  await readBack();
  assert.equal((await sending).kind, 'done');
  assert.deepEqual(uploaded.map(({ item, name, draft }) => [item, name, draft]), [[8, 'a.png', false], [8, 'b.csv', false]]);
  assert.deepEqual(own(8), ['b.csv refused']);
  assert.equal(kanban.state().said, '#8: b.csv was not added. The project has no room.');
  assert.deepEqual(kanban.attaching('new', null).choice.files, []);
});

test('a form cancelled while it is on its way loses its files only when it is refused', async () => {
  for (const [change, went] of /** @type {const} */ ([[CREATED, 2], [refused('No.'), 0]])) {
    /** @type {(answer: ChangeOutcome) => void} */
    let answer = () => {};
    const all = await withItem({ change: new Promise((resolve) => { answer = resolve; }) });
    const sending = create(all);
    all.kanban.forget('new', null);
    answer(change);
    await all.readBack();
    await sending;
    assert.equal(all.uploaded.length, went);
    assert.deepEqual(all.kanban.attaching('new', null).choice.files, []);
  }
});
