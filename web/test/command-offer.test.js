import assert from 'node:assert/strict';
import { test } from 'node:test';

import { fieldCommands } from '../src/command-offer.js';

/** A field with what `|` marks as its caret. @param {string} drawn */
const field = (drawn) => ({ value: drawn.replace('|', ''), selectionStart: drawn.indexOf('|'), selectionEnd: drawn.indexOf('|') });

/** A row for whatever is typed but `usr`, which begins no action. @param {string} typed */
const offered = (typed) => ({
  label: 'Actions',
  rows: typed.startsWith('u') ? [] : [{ key: typed, name: typed, under: '', isWhole: true, label: typed, words: '', act: null, goesOn: false }],
});

/** The actions of one field, and how it is written in. */
function desk() {
  const one = field('|');
  const commands = fieldCommands();
  commands.offer(() => [{ field: one, offered }]);
  const source = commands.source({ renew: () => {} });
  return {
    source,
    /** What is offered once the field was typed into so. @param {string} drawn @param {string | null} [data] */
    typed(drawn, data = null) {
      source.typed(Object.assign(one, field(drawn)), data);
      return source.offered(one)?.typed ?? null;
    },
    /** What is offered once the caret was moved there. @param {string} drawn */
    moved: (drawn) => source.offered(Object.assign(one, field(drawn)))?.typed ?? null,
    away: () => source.putAway(one),
  };
}

/** @type {[string, string | null][]} */
const CARETS = [
  ['/|', ''],
  ['/ne|', 'ne'],
  ['/|Keep the button', ''],
  ['|/new', null],
  [' /new|', null],
  ['See /new|', null],
  ['/usr|', null],
];

for (const [drawn, typed] of CARETS) {
  test(`what is called where ${JSON.stringify(drawn)} was typed is ${JSON.stringify(typed)}`, () => {
    assert.equal(desk().typed(drawn), typed);
  });
}

test('a caret that is only moved behind the sign calls nothing, since a path can stand there', () => {
  const { typed, moved } = desk();
  typed('/usr/bin is missing|');
  assert.equal(moved('/|usr/bin is missing'), null);
});

test('an action whose list was put away stays without one until its sign is typed anew', () => {
  const { typed, away } = desk();
  typed('/n|', 'n');
  away();
  assert.equal(typed('/ne|', 'e'), null);
  assert.equal(typed('/|', '/'), '');
});

test('a field that offers no actions has none', () => {
  const { source } = desk();
  const comment = field('/|');
  source.typed(comment, '/');
  assert.equal(source.offered(comment), null);
});

test('a list that is open is told when other actions can be done, and when one can no more', () => {
  const commands = fieldCommands();
  let told = 0;
  commands.source({ renew: () => { told += 1; } });
  commands.offer(() => []);
  assert.equal(told, 1);
});
