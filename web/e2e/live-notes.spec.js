// @ts-check
/**
 * Notes that several people have open, with the libraries of Yjs that their editors use: nothing is lost and nothing
 * stands twice after any order of changes, a server that loses its power, a database that is put back from a copy,
 * and a long absence.
 */

import { setTimeout as pause } from 'node:timers/promises';

import { expect, test as base } from '@playwright/test';

import { serverBinary } from './fixtures.js';
import { LiveEditor } from './live-editor.js';
import { KEEPS_NOTES, eraseVersions, keepNotes, readNote, writeNote } from './notes-api.js';
import { startServer } from './server-process.js';

const NOTE = 'Plan.md';
const TEXT = 'One\n\nTwo\n\nThree\n';

/**
 * @typedef {{ server: import('./server-process.js').RunningServer, note: { document: number, version: number } }} Kept
 * @type {import('@playwright/test').TestType<{ kept: Kept, editors: (who: 'alice' | 'bob') => LiveEditor }, {}>}
 */
const test = base.extend({
  /** A server with one note. */
  kept: async ({}, /** @type {(kept: Kept) => Promise<void>} */ use) => {
    const server = await startServer(serverBinary(), KEEPS_NOTES);
    try {
      await keepNotes(server.url, server.adminToken);
      await use({ server, note: await writeNote(server.url, server.adminToken, NOTE, TEXT) });
    } finally {
      await server.stop();
    }
  },
  /** Makes editors with the note, whose connections end with the case. */
  editors: async (/** @type {{ kept: Kept }} */ { kept }, /** @type {(make: (who: 'alice' | 'bob') => LiveEditor) => Promise<void>} */ use) => {
    /** @type {LiveEditor[]} */
    const made = [];
    await use((who) => {
      const token = who === 'alice' ? kept.server.adminToken : kept.server.memberToken;
      const editor = new LiveEditor(token, kept.note.document);
      made.push(editor);
      return editor;
    });
    for (const editor of made) {
      editor.disconnect();
      editor.presence?.destroy();
    }
  },
});

/**
 * Numbers below a bound, the same ones for the same seed.
 * @param {number} seed
 * @returns {(below: number) => number}
 */
function numbers(seed) {
  let state = seed;
  return (below) => {
    state = (Math.imul(state, 1_103_515_245) + 12_345) >>> 0;
    return (state >>> 8) % below;
  };
}

const WORDS = ['a', 'word ', '\n\n', '🙂', '👩‍👩‍👧', 'ї', 'é', '- item\n', '🇺🇦 flag', '\t', '[[Plan]]'];

/**
 * Makes one change as an editor does: some words typed, taken out or replaced, several changes at once, or the last
 * one taken back and done again. It may cut a sign in two that takes two units.
 * @param {LiveEditor} editor
 * @param {(below: number) => number} next
 */
function change({ doc, text, undo }, next) {
  if (doc === undefined || text === undefined || undo === undefined) {
    return;
  }
  const put = () => text.insert(next(text.length + 1), WORDS[next(WORDS.length)] ?? '');
  const take = () => {
    const at = next(text.length + 1);
    text.delete(at, Math.min(next(6), text.length - at));
  };
  switch (next(8)) {
    case 0:
      undo.undo();
      break;
    case 1:
      undo.redo();
      break;
    case 2:
    case 3:
      take();
      break;
    case 4:
      doc.transact(() => {
        take();
        put();
        put();
      });
      break;
    default:
      put();
  }
}

/** How many times `words` stands in `text`. @param {string} text @param {string} words */
const times = (text, words) => text.split(words).length - 1;

test('whatever two people do at once ends in one text, which is the one that is stored', async ({ kept: { server }, editors }) => {
  test.setTimeout(120_000);
  const [alice, bob] = [editors('alice'), editors('bob')];
  await alice.connect(server.url);
  await bob.connect(server.url);
  const [ofAlice, ofBob] = [numbers(7), numbers(99)];
  for (let round = 0; round < 8; round += 1) {
    for (let count = 0; count < 150; count += 1) {
      change(alice, ofAlice);
      change(bob, ofBob);
    }
    // No faster than a server takes messages of one connection.
    await pause(1_000);
    await alice.stored();
    await bob.stored();
    await alice.until(() => alice.says() === bob.says(), 'both have the same text');
  }
  expect((await readNote(server.url, server.memberToken, NOTE)).text).toBe(alice.says());
});

test('each sees who has the note open and where they are', async ({ kept: { server }, editors }) => {
  const [alice, bob] = [editors('alice'), editors('bob')];
  await alice.connect(server.url);
  await bob.connect(server.url);
  const writer = bob.doc?.clientID ?? 0;
  bob.presence?.setLocalState({ at: 3 });
  await alice.until(() => alice.presence?.getStates().get(writer)?.at === 3, 'alice sees where bob is');
  expect(alice.people.map(({ handle }) => handle).sort()).toEqual(['alice', 'bob']);
  bob.disconnect();
  await alice.until(() => !alice.presence?.getStates().has(writer) && alice.people.length === 1, 'bob is gone');
});

test('a server that loses its power keeps what it said is stored, and gets the rest once', async ({ kept: { server }, editors }) => {
  const alice = editors('alice');
  await alice.connect(server.url);
  alice.text?.insert(3, ' stored');
  await alice.stored();
  await server.kill();
  await server.startAgain();
  expect((await readNote(server.url, server.adminToken, NOTE)).text).toBe('One stored\n\nTwo\n\nThree\n');

  await alice.connect(server.url);
  alice.text?.insert(0, 'On its way. ');
  await server.kill();
  alice.text?.insert(0, 'Alone. ');
  await server.startAgain();
  expect(await alice.connect(server.url, 5)).toEqual({ kind: 'opened' });
  await alice.stored();
  const { text } = await readNote(server.url, server.adminToken, NOTE);
  expect(text).toBe('Alone. On its way. One stored\n\nTwo\n\nThree\n');
});

test.describe('a database that is put back from a copy', () => {
  /**
   * Brings the editor back to the server, by the way that the server names.
   * @param {LiveEditor} editor
   * @param {string} url
   */
  async function comesBack(editor, url) {
    const goesOn = await editor.connect(url, 5);
    if (goesOn.kind === 'rejoin' && !goesOn.isStored) {
      await editor.rejoin(url, goesOn, 'comes-back');
    }
    return goesOn.kind;
  }

  test('gets back what was written after it was made', async ({ kept: { server }, editors }) => {
    const alice = editors('alice');
    await alice.connect(server.url);
    alice.text?.insert(3, ' early');
    await alice.stored();
    await server.kill();
    await server.copyDatabase('copy.db');
    await server.startAgain();
    await alice.connect(server.url);
    alice.text?.insert(0, 'Late. ');
    await alice.stored();
    await server.kill();
    await server.restoreDatabase('copy.db');
    await server.startAgain();
    expect(await comesBack(alice, server.url)).toBe('opened');
    await alice.stored();
    expect((await readNote(server.url, server.adminToken, NOTE)).text).toBe('Late. One early\n\nTwo\n\nThree\n');
  });

  test('has what somebody wrote as a whole once, when the joint text had it only after the copy', async ({ kept: { server, note }, editors }) => {
    const alice = editors('alice');
    await alice.connect(server.url);
    await alice.stored();
    // A server that was just started has the note open for nobody, so bob's text is in no joint one yet.
    await server.kill();
    await server.startAgain();
    await writeNote(server.url, server.memberToken, NOTE, 'One\n\nTwo of bob\n\nThree\n', note.version);
    await server.kill();
    await server.copyDatabase('copy.db');
    await server.startAgain();
    await alice.connect(server.url);
    await alice.until(() => alice.says().includes('of bob'), 'alice has what bob wrote');
    alice.text?.insert(0, 'Late. ');
    await alice.stored();
    await server.kill();
    await server.restoreDatabase('copy.db');
    await server.startAgain();
    // Somebody else opens it first, and the joint text gets what bob wrote another time.
    await editors('bob').connect(server.url);
    expect(await comesBack(alice, server.url)).toBe('rejoin');
    expect((await readNote(server.url, server.adminToken, NOTE)).text).toBe('Late. One\n\nTwo of bob\n\nThree\n');
  });

  test('has the text once, when nobody had it open before the copy', async ({ kept: { server }, editors }) => {
    await server.kill();
    await server.copyDatabase('copy.db');
    await server.startAgain();
    const alice = editors('alice');
    await alice.connect(server.url);
    alice.text?.insert(0, 'Late. ');
    await alice.stored();
    await server.kill();
    await server.restoreDatabase('copy.db');
    await server.startAgain();
    expect(await comesBack(alice, server.url)).toBe('rejoin');
    const { text } = await readNote(server.url, server.adminToken, NOTE);
    expect(text).toBe(`Late. ${TEXT}`);
    expect(times(text, 'Three')).toBe(1);
  });
});

test('what was written during a long absence is put onto what others wrote', async ({ kept: { server, note }, editors }) => {
  const alice = editors('alice');
  await alice.connect(server.url);
  await alice.stored();
  alice.disconnect();
  alice.text?.insert(3, ' of alice');
  await writeNote(server.url, server.memberToken, NOTE, 'One\n\nTwo of bob\n\nThree\n', note.version);
  const goesOn = await alice.connect(server.url, 3600);
  if (goesOn.kind !== 'rejoin') {
    throw new Error(`it was ${goesOn.kind}`);
  }
  expect(goesOn.isStored).toBe(false);
  await alice.rejoin(server.url, goesOn, 'after-an-hour');
  // The answer may have been lost, and the editor asks once more.
  await alice.rejoin(server.url, goesOn, 'after-an-hour');
  alice.forget();
  await alice.connect(server.url);
  expect(alice.says()).toBe('One of alice\n\nTwo of bob\n\nThree\n');
});

test('a copy that holds erased words gives way to the text without them', async ({ kept: { server, note }, editors }) => {
  const alice = editors('alice');
  await alice.connect(server.url);
  await alice.stored();
  alice.disconnect();
  await writeNote(server.url, server.memberToken, NOTE, 'One\n', note.version);
  await alice.connect(server.url);
  await alice.until(() => alice.says() === 'One\n', 'alice has the later text');
  await alice.stored();
  alice.disconnect();
  await eraseVersions(server.url, server.adminToken, NOTE, [note.version]);
  expect(await alice.connect(server.url, 5)).toEqual({ kind: 'fresh' });
  expect(alice.says()).toBe('One\n');
});
