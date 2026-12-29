/** What a person typed and did not send, over a reload of the board in the same tab. */

import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { ofPerson } from '../src/tab-keep.js';
import { card } from './kanban-sample.js';
import { settle, showing, tab } from './kanban-harness.js';

/** @typedef {import('../src/kanban-gateway.js').ChangeOutcome} ChangeOutcome */

const ABOUT = { id: 1, label: '#1' };

/** @type {[string, string][]} */
const TYPED = [['text', 'See the log']];

let pages = 0;

/** The board as a tab shows it after each reload. @param {import('../src/tab-keep.js').Texts} kept @param {ChangeOutcome} [change] */
function opened(kept, change) {
  pages += 1;
  return showing([card({ id: 1 })], { storage: () => kept, keysAfter: pages * 100, ...(change === undefined ? {} : { change }) });
}

/** Sends what was typed as a comment, and lets the board be read again. @param {Awaited<ReturnType<typeof opened>>} page */
async function comment({ kanban, boards }) {
  const sending = kanban.send('note', ABOUT, filledWith(kanban.draft('note', 1)), []);
  await settle();
  boards.shift()?.({ kind: 'failed' });
  await sending;
}

test('the words of a comment, of an item and those to somebody outlive a reload, until they are sent or put away', async () => {
  const kept = tab();
  const first = await opened(kept);
  first.kanban.keep('note', 1, TYPED);
  first.kanban.keep('tell', 1, [['text', 'Round it up']], 'r-1');
  first.kanban.keep('edit-note', 1, [['text', 'It rounds up'], ['only_from', 'It rounds']], '5');
  first.kanban.keep('edit', 1, [['summary', 'It is rounded']]);
  first.kanban.keep('hold', 1, [['until', 'me'], ['text', 'Wait for the rates']]);
  first.kanban.keep('new', null, [['title', 'Weigh a parcel'], ['summary', '']], 'part 1');
  first.kanban.keep('new', null, [['title', ''], ['summary', 'It is weighed']]);
  first.kanban.keep('write', 1, [['subject', '#1'], ['body', 'Is it yours?']], 'bob');

  const second = await opened(kept);
  assert.deepEqual(second.kanban.draft('note', 1), TYPED);
  assert.deepEqual(second.kanban.draft('tell', 1, 'r-1'), [['text', 'Round it up']]);
  assert.deepEqual(second.kanban.draft('edit-note', 1, '5'), [['text', 'It rounds up'], ['only_from', 'It rounds']]);
  assert.deepEqual(second.kanban.draft('edit', 1), [['summary', 'It is rounded']]);
  assert.deepEqual(second.kanban.draft('hold', 1), [], 'the words of any other form last as long as the page');
  assert.match(second.kanban.left('note', 1), /not sent yet/);
  assert.match(second.kanban.left('edit-note', 1, '5'), /not saved yet/);
  assert.deepEqual(second.kanban.draft('new', null, 'part 1'), [['title', 'Weigh a parcel'], ['summary', '']]);
  assert.match(second.kanban.left('new', null), /not created yet/);
  assert.match(second.kanban.left('write', 1, 'bob'), /not sent yet/);
  await comment(second);
  second.kanban.forget('tell', 1, 'r-1');
  second.kanban.forget('new', null);
  second.kanban.keep('edit-note', 1, [['text', ' ']], '5');

  const { kanban } = await opened(kept);
  assert.deepEqual([kanban.draft('note', 1), kanban.draft('tell', 1, 'r-1'), kanban.draft('edit-note', 1, '5')], [[], [], []]);
  assert.equal(kanban.left('note', 1), '');
  assert.deepEqual(kanban.draft('new', null), []);
});

test('the comments whose changes were left unsaved are found by their item, on a later page too', async () => {
  const kept = tab();
  const first = await opened(kept);
  first.kanban.keep('edit-note', 1, [['text', 'It rounds up']], '5');
  first.kanban.keep('edit-note', 1, [['text', '']], '6');
  first.kanban.keep('edit-note', 12, [['text', 'Another item']], '7');
  first.kanban.keep('note', 1, TYPED);
  assert.deepEqual(first.kanban.unmade('edit-note', 1), ['5']);
  const { kanban } = await opened(kept);
  assert.deepEqual(kanban.unmade('edit-note', 1), ['5']);
  kanban.forget('edit-note', 1, '5');
  assert.deepEqual(kanban.unmade('edit-note', 1), []);
});

test('a comment that was made is not kept for the next page, also when this one is left before the board is read again', async () => {
  const kept = tab();
  const { kanban } = await opened(kept);
  kanban.keep('note', 1, TYPED);
  kanban.send('note', ABOUT, filledWith(kanban.draft('note', 1)), []);
  await settle();
  assert.deepEqual(kanban.draft('note', 1), TYPED, 'the form shows what was sent until the comment is read');
  assert.deepEqual((await opened(kept)).kanban.draft('note', 1), []);
});

test('a comment that got no answer goes again under its key after a reload, and its form says so until it was refused', async () => {
  const kept = tab();
  const first = await opened(kept, { kind: 'unknown' });
  first.kanban.keep('note', 1, TYPED);
  await comment(first);

  const second = await opened(kept, { kind: 'refused', code: 'too_long', message: 'Too long.', details: {} });
  assert.match(second.kanban.left('note', 1), /it is added once/);
  await comment(second);
  assert.equal(second.sent[0]?.body?.key, first.sent[0]?.body?.key);
  assert.match(second.kanban.left('note', 1), /it is added once/, 'the first one may still be there');

  second.kanban.keep('note', 1, [['text', 'See the other log']]);
  const words = (await opened(kept)).kanban.left('note', 1);
  assert.match(words, /may be there already/);
  assert.doesNotMatch(words, /once/, 'the words that were sent are not these');
  await comment(second);
  assert.notEqual(second.sent[1]?.body?.key, first.sent[0]?.body?.key);
  assert.match((await opened(kept)).kanban.left('note', 1), /not sent yet/);
});

test('a comment whose files are not there after a reload is not said to be the same one', async () => {
  const kept = tab();
  const page = await opened(kept, { kind: 'unknown' });
  page.kanban.keep('note', 1, TYPED);
  page.kanban.attaching('note', 1).add([{ name: 'a.png', content: new Blob(['a']) }]);
  await comment(page);
  assert.match((await opened(kept)).kanban.left('note', 1), /Look at the board before you send it again/);
});

test('words that come back after a reload say how many files do not, until files are chosen again', async () => {
  const kept = tab();
  const page = await opened(kept);
  const [log, plan] = [{ name: 'a.log', content: new Blob(['a']) }, { name: 'b.pdf', content: new Blob(['b']) }];
  page.kanban.keep('note', 1, TYPED);
  page.kanban.attaching('note', 1).add([log, plan]);
  assert.doesNotMatch(page.kanban.left('note', 1), /file/, 'they stand beside the words');

  const reading = await opened(kept);
  reading.kanban.keep('note', 1, [['text', 'See the log at']]);
  assert.equal(reading.kanban.attaching('note', 1).paste({ text: 'https://example.com', files: [] }), false);
  assert.match(reading.kanban.left('note', 1), /The 2 files you chose are not kept/, 'a pasted text is no file');

  const next = await opened(kept);
  assert.match(next.kanban.left('note', 1), /The 2 files you chose are not kept/);
  next.kanban.attaching('note', 1).add([log]);
  assert.doesNotMatch(next.kanban.left('note', 1), /file/);

  const last = await opened(kept);
  assert.match(last.kanban.left('note', 1), /The file you chose is not kept/);
  const { choice, add } = last.kanban.attaching('note', 1);
  assert.equal(choice.files.length, 0);
  add([log]);
  last.kanban.attaching('note', 1).take(last.kanban.attaching('note', 1).choice.files[0]?.key ?? '');
  assert.doesNotMatch((await opened(kept)).kanban.left('note', 1), /file/, 'a person who took it off wants none');
});

test('files chosen before any word are said to be gone too, once', async () => {
  const kept = tab();
  const page = await opened(kept);
  page.kanban.attaching('note', 1).add([{ name: 'a.log', content: new Blob(['a']) }]);

  const next = await opened(kept);
  assert.equal(next.kanban.left('note', 1), 'The file you chose is not kept when you leave the page. Choose it again.');
  assert.equal(next.kanban.left('note', 1), 'The file you chose is not kept when you leave the page. Choose it again.', 'for as long as the page is open');
  assert.deepEqual(next.kanban.unmade('note', 1), [], 'no words wait there');
  next.kanban.keep('note', 1, [['text', 'S']]);
  next.kanban.keep('note', 1, [['text', '']]);
  assert.equal((await opened(kept)).kanban.left('note', 1), '');
});

test('what is no draft is none, and what one person typed is not shown to another in the same tab', async () => {
  const kept = tab();
  const making = { told: '{}', entries: TYPED, key: 'k-1', unheard: 1, whole: true };
  const whole = { entries: TYPED, making, files: 0 };
  /** @param {unknown} text */
  const readBack = async (text) => {
    kept.setItem('yw.draft.note 1 ', typeof text === 'string' ? text : JSON.stringify(text));
    return (await opened(kept)).kanban.draft('note', 1);
  };
  assert.deepEqual(await readBack(whole), TYPED);
  for (const broken of ['', '[]', { ...whole, entries: [['text']] }, { ...whole, making: { ...making, key: 1 } }, { ...whole, files: 'a.log' }]) {
    assert.deepEqual(await readBack(broken), [], JSON.stringify(broken));
  }
  const { kanban } = await opened(ofPerson(kept, '7'));
  kanban.keep('note', 1, TYPED);
  assert.deepEqual((await opened(ofPerson(kept, '17'))).kanban.draft('note', 1), []);
  assert.deepEqual((await opened(ofPerson(kept, '7'))).kanban.draft('note', 1), TYPED);
});
