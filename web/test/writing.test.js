import assert from 'node:assert/strict';
import { test } from 'node:test';

import { MARKS } from '../src/writing.js';

/** @typedef {keyof typeof MARKS} Mark */

/** @typedef {[Mark, string, string][]} Presses a mark, the field before its press and after it */

/** What stands around the selection in a drawing: braces where the words have brackets of their own. @param {string} drawn */
const sides = (drawn) => (drawn.includes('{') ? { open: '{', close: '}' } : { open: '[', close: ']' });

/**
 * A field drawn with `[` `]` or `{` `}` around what is selected, or `|` where the caret stands.
 * @param {string} drawn
 */
function fieldOf(drawn, maxLength = -1) {
  const { open, close } = sides(drawn);
  const caret = drawn.indexOf('|');
  const start = caret === -1 ? drawn.indexOf(open) : caret;
  const end = caret === -1 ? drawn.indexOf(close) - 1 : caret;
  return { value: drawn.replace('|', '').replace(open, '').replace(close, ''), start, end, maxLength };
}

/** The field after a press, drawn the same way. @param {Mark} mark @param {string} drawn @param {number} [maxLength] */
function pressed(mark, drawn, maxLength) {
  const { open, close } = sides(drawn);
  const field = fieldOf(drawn, maxLength);
  const written = MARKS[mark](field);
  assert.ok(written.kind === 'put', 'the words fit');
  const { from, to, words, start, end } = written;
  const value = field.value.slice(0, from) + words + field.value.slice(to);
  return start === end
    ? `${value.slice(0, start)}|${value.slice(start)}`
    : `${value.slice(0, start)}${open}${value.slice(start, end)}${close}${value.slice(end)}`;
}

/** @param {string} rule @param {Presses} rows */
function presses(rule, rows) {
  for (const [mark, before, after] of rows) {
    test(`${rule}: ${mark} makes ${JSON.stringify(after)} of ${JSON.stringify(before)}`, () => {
      assert.equal(pressed(mark, before), after);
    });
  }
}

presses('marks go around what is selected, and blanks at its edges stay outside', [
  ['bold', 'say [word] now', 'say **[word]** now'],
  ['italic', '[word]', '*[word]*'],
  ['bold', 'say[ word\n] now', 'say **[word]**\n now'],
  ['italic', '*[word]', '**[word]*'],
]);

presses('with nothing to wrap the caret stands between the marks', [
  ['bold', 'wo|rd', 'wo**|**rd'],
  ['bold', 'a [ ] b', 'a  **|** b'],
  ['code', '|', '`|`'],
]);

presses('a second press takes the marks away', [
  ['bold', 'say **[word]** now', 'say [word] now'],
  ['bold', '[**word**]', '[word]'],
  ['bold', 'wo**|**rd', 'wo|rd'],
  ['code', '`|`', '|'],
]);

presses('one star is italic, two are bold, three are both', [
  ['italic', '*[word]*', '[word]'],
  ['italic', '**[word]**', '***[word]***'],
  ['italic', '***[word]***', '**[word]**'],
  ['bold', '*[word]*', '***[word]***'],
  ['bold', '***[word]***', '*[word]*'],
]);

presses('each line with words is wrapped by itself, after its list mark', [
  ['bold', '[one\n\ntwo]', '**[one**\n\n**two]**'],
  ['bold', '**[one**\n\n**two]**', '[one\n\ntwo]'],
  ['bold', '[**one**\ntwo]', '[**one**\n**two]**'],
  ['bold', '[- one\n  2) two\n]', '- **[one**\n  2) **two]**\n'],
]);

presses('what a line begins with stays outside the marks', [
  ['bold', '{> > word}', '> > **{word}**'],
  ['bold', '{- [ ] task}', '- [ ] **{task}**'],
  ['bold', '{1. [x] done\n* [X] sent}', '1. [x] **{done**\n* [X] **sent}**'],
  ['bold', '{[x] done}', '**{[x] done}**'],
  ['bold', '{# Title}', '# **{Title}**'],
  ['bold', '{###### Title}', '###### **{Title}**'],
  ['bold', '{#12 is open}', '**{#12 is open}**'],
]);

presses('spans of one mark among the words become one span with them', [
  ['bold', '[**one** and **two**]', '**[one and two]**'],
  ['italic', '[*one* and *two*]', '*[one and two]*'],
  ['italic', '[*one* and **two**]', '*[one and **two**]*'],
  ['italic', '[*one* 2 * 3 is 4*5]', '*[one 2 * 3 is 4*5]*'],
  ['bold', '**[one** and **two]**', '**[one and two]**'],
  ['bold', '**one [two** three]', '**one [two three]**'],
  ['italic', '[`ls *.rs` or `rm a*`]', '*[`ls *.rs` or `rm a*`]*'],
]);

presses('words inside a longer span of the mark have it, and the press takes the span off', [
  ['bold', '**one [two] three**', 'one [two] three'],
  ['bold', '**one t|wo**', 'one t|wo'],
]);

test('a second press on the span that two became takes its marks away', () => {
  assert.equal(pressed('bold', pressed('bold', '[**one** and **two**]')), '[one and two]');
});

presses('code in one line stands in backticks that the words cannot close', [
  ['code', 'run [npm test] now', 'run `[npm test]` now'],
  ['code', 'run `[npm test]` now', 'run [npm test] now'],
  ['code', '[a`b]', '``[a`b]``'],
  ['code', '[`a` b]', '`` [`a` b] ``'],
  ['code', '[a `b`]', '`` [a `b`] ``'],
  ['code', '[`a` and `b`]', '`` [`a` and `b`] ``'],
  ['code', '`` [`a` and `b`] ``', '[`a` and `b`]'],
]);

presses('code of several lines is fenced on lines of its own', [
  ['code', '[a\nb]', '```\n[a\nb]\n```'],
  ['code', 'see [a\nb] now', 'see \n```\n[a\nb]\n```\n now'],
  ['code', '  [a\n  b]\n', '```\n[  a\n  b]\n```\n'],
  ['code', '[a\n```\nb]', '````\n[a\n```\nb]\n````'],
  ['code', '````\n[a\n```\nb]\n````', '[a\n```\nb]'],
  ['code', '```\n[a\nb]\n```', '[a\nb]'],
  ['code', '[```\n```]', '|'],
  ['code', '[```js\na\n```]', '[a]'],
  ['code', '```\na\n```\n[x\ny]\n```\nb\n```', '```\na\n```\n```\n[x\ny]\n```\n```\nb\n```'],
]);

presses('a list marks every line the selection touches, and numbers those with words', [
  ['list', '[one\ntwo\nthree]', '- [one\n- two\n- three]'],
  ['numbered', '[one\n\ntwo]', '1. [one\n\n2. two]'],
  ['list', 'one\n[tw]o\nthree', 'one\n- [tw]o\nthree'],
  ['list', '[one\n]two', '- [one\n]two'],
]);

presses('a list mark is replaced, never doubled, and taken off where every line has it', [
  ['list', '- [one\n- two]', '[one\ntwo]'],
  ['numbered', '1. [one\n7) two]', '[one\ntwo]'],
  ['list', '[1. one\ntwo]', '- [one\n- two]'],
  ['numbered', '[* one\n  + two]', '1. [one\n  2. two]'],
]);

presses('an empty line gets a list mark, and the caret stands behind it', [
  ['list', '|\nabc', '- |\nabc'],
  ['numbered', 'a\n|  ', 'a\n  1. |'],
]);

test('a press that would overfill the field changes nothing and says by how many characters', () => {
  assert.equal(pressed('bold', '[word]', 8), '**[word]**', 'the limit itself fits');
  assert.deepEqual(MARKS.bold(fieldOf('[word]', 7)), { kind: 'over', by: 1 });
});

test('marks come off a field that already holds more than its limit', () => {
  assert.equal(pressed('bold', '**[word]**', 3), '[word]');
});
