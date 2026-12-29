import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filesFor, toAsk, wordsAfter, wordsFor } from '../src/repository-files.js';

/** @typedef {import('../src/repository-files.js').KnownFiles} KnownFiles */

/** What a machine named at the time 0. @param {readonly string[]} names @param {Partial<KnownFiles>} [said] @returns {KnownFiles} */
const known = (names, said = {}) => ({ names, whole: true, sought: '', at: 0, ...said });

/** The paths offered for a typed word. @param {readonly string[]} names @param {string} typed */
const offered = (names, typed) => filesFor(known(names), typed).map(({ path }) => path);

test('files whose names begin with what is typed come first, then those with it in the name, then in a folder', () => {
  const names = ['docs/asks/readme.md', 'web/src/task.js', 'web/test/Ask.test.js', 'README.md', 'crates/app/src/asks.rs'];
  assert.deepEqual(offered(names, 'aSk'), ['web/test/Ask.test.js', 'crates/app/src/asks.rs', 'web/src/task.js', 'docs/asks/readme.md']);
});

test('a word with a slash is looked for in paths, those that begin with it first', () => {
  const names = ['web/app/notes.md', 'apple.txt', 'crates/app/src/lib.rs', 'app/main.rs'];
  assert.deepEqual(offered(names, 'App/'), ['app/main.rs', 'web/app/notes.md', 'crates/app/src/lib.rs']);
});

test('with nothing typed the first ten files the machine named are offered', () => {
  const names = Array.from({ length: 11 }, (_, index) => `notes/${11 - index}.md`);
  assert.deepEqual(offered(names, ''), names.slice(0, 10));
});

test('a file is offered with its path, its name and the folder it is in', () => {
  assert.deepEqual(filesFor(known(['README.md', 'crates/app/src/asks.rs']), ''), [
    { path: 'README.md', name: 'README.md', folder: '' },
    { path: 'crates/app/src/asks.rs', name: 'asks.rs', folder: 'crates/app/src' },
  ]);
});

/** @type {[string, string][]} */
const PUT_IN = [
  ['crates/app/src/asks.rs', '`crates/app/src/asks.rs`'],
  ['docs/release notes.md', '`docs/release notes.md`'],
  ['docs/Мои\u0306.md', '`docs/Мои\u0306.md`'],
  ['web/<b>.js', '`web/<b>.js`'],
  ['docs/a`b.md', '`` docs/a`b.md ``'],
  ['docs/a``b`.md', '``` docs/a``b`.md ```'],
];

for (const [path, words] of PUT_IN) {
  test(`what is put in for ${JSON.stringify(path)} is ${JSON.stringify(words)}`, () => {
    assert.equal(wordsFor(path), words);
  });
}

test('where the person opened the code themselves the path goes in as it is', () => {
  assert.equal(wordsAfter('`', 'docs/a`b.md'), 'docs/a`b.md');
  assert.equal(wordsAfter(' ', 'docs/a.md'), '`docs/a.md`');
});

const all = known([]);
const some = known([], { whole: false });
const allForAsk = known([], { sought: 'ask' });
const someForWord = known([], { whole: false, sought: 'мой' });
const allForAsks = known([], { sought: 'asks' });
const someForAsks = known([], { whole: false, sought: 'asks' });

/** @type {[string, KnownFiles | null, string, number, boolean, { sought: string } | null][]} */
const ASKS = [
  ['with nothing known, every file is asked for', null, 'ask', 0, false, { sought: '' }],
  ['while a question waits, no second one is asked', null, 'ask', 0, true, null],
  ['a list of every file holds for a minute', all, 'ask', 60_000, false, null],
  ['a list of every file over a minute old is asked for anew', all, 'ask', 60_001, false, { sought: '' }],
  ['an old list that was not all is asked for anew with no word under three letters', some, 'as', 60_001, false, { sought: '' }],
  ['an old list that was not all is asked for anew with a word of three letters', some, 'ask', 60_001, false, { sought: 'ask' }],
  ['all the files for a word are all of them for a longer word that has it', allForAsk, 'Tasks', 0, false, null],
  ['all the files for a word say nothing of another word', allForAsk, 'tell', 0, false, { sought: 'tell' }],
  ['all the files for a word say nothing of two letters that do not have it', allForAsks, 'ta', 0, false, { sought: '' }],
  ['a part of the files for a word is not the list to show with nothing typed', someForAsks, '', 0, false, { sought: '' }],
  ['an old list of all the files for a word is asked for anew with the word typed now', allForAsks, 'tabl', 60_001, false, { sought: 'tabl' }],
  ['a list that is not all is not asked about under three letters', some, 'as', 0, false, null],
  ['a list that is not all is asked about from the third letter', some, 'ask', 0, false, { sought: 'ask' }],
  ['a list that is not all is not asked for again for its own word, however the word is typed', someForWord, 'Мои\u0306', 60_000, false, null],
  ['the word of a list over a minute old is asked for again', someForWord, 'Мои\u0306', 60_001, false, { sought: 'Мои\u0306' }],
];

for (const [rule, files, typed, now, waiting, question] of ASKS) {
  test(rule, () => {
    assert.deepEqual(toAsk(files, typed, now, waiting), question);
  });
}

test('a word is asked for by its first 200 characters, a letter outside the basic plane being one', () => {
  const long = '𝔞'.repeat(201);
  const sent = '𝔞'.repeat(200);
  assert.deepEqual(toAsk(some, long, 0, false), { sought: sent });
  assert.equal(toAsk(known([], { whole: false, sought: sent }), long, 0, false), null, 'the list is that of the word as it was sent');
});
