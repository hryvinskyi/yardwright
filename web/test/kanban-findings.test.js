import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filledWith } from '../src/kanban-filled.js';
import { canPickFindings, findingsOutlook, textOfFindings, withFindings } from '../src/kanban-findings.js';
import { LONGEST } from '../src/kanban-words.js';
import { standing, text } from './kanban-sample.js';

/** @typedef {import('../src/kanban-findings.js').Picked} Picked */

/** @param {number} seq @param {number} place @param {Partial<import('../src/kanban-steps.js').Finding>} [over] @returns {Picked} */
const picked = (seq, place, over = {}) => ({ seq, place, finding: { path: 'src/round.rs', line: 12, text: text('It rounds twice.'), ...over } });

const FEES = { path: 'src/fees.rs', line: 3, text: text('The fee is lost.\n') };

/** @type {[string, readonly Picked[], string][]} */
const TOLD = [
  ['one names its file and line, and is told as it was written', [picked(4, 0)], 'src/round.rs, line 12\nIt rounds twice.'],
  [
    'several stand in the order they were found in, whichever was ticked first',
    [picked(9, 0, FEES), picked(4, 1, FEES), picked(4, 0)],
    'src/round.rs, line 12\nIt rounds twice.\n\nsrc/fees.rs, line 3\nThe fee is lost.\n\nsrc/fees.rs, line 3\nThe fee is lost.',
  ],
  [
    'one that was cut says how much of its text is missing',
    [picked(4, 0, { text: { start: 'It rounds', leftOut: 900, end: 'in the end.' } })],
    'src/round.rs, line 12\nIt rounds\n… 900 bytes left out …\nin the end.',
  ],
  [
    'a character that no message can hold is replaced',
    [picked(4, 0, { path: 'src/a\nb.rs', text: text('A bell\u0007 rings.\n\tTwice.') })],
    'src/a\u{FFFD}b.rs, line 12\nA bell\u{FFFD} rings.\n\tTwice.',
  ],
];

for (const [what, some, says] of TOLD) {
  test(`of the findings for the agent ${what}`, () => assert.equal(textOfFindings(some), says));
}

test('findings are put under what stands in the form, with room for more words under them', () => {
  assert.equal(withFindings('', 'src/round.rs, line 12\nIt rounds twice.'), 'src/round.rs, line 12\nIt rounds twice.\n\n');
  assert.equal(withFindings('Keep the button.\n', 'src/round.rs, line 12\nIt rounds twice.'), 'Keep the button.\n\nsrc/round.rs, line 12\nIt rounds twice.\n\n');
});

/** @type {[string, Partial<import('../src/kanban-runs.js').Standing>, { taken: boolean } | null, import('../src/kanban-whose.js').RunClaim, boolean][]} */
const PICKS = [
  ['its pull request waits', { state: 'waiting_for_person' }, null, 'stands', true],
  ['words wait beside the pull request', { state: 'waiting_for_person' }, { taken: false }, 'stands', true],
  ['the run is given what was said', { state: 'waiting_for_person' }, { taken: true }, 'stands', false],
  ['the agent works', { state: 'implementing' }, null, 'stands', false],
  ['the run has no claim any more', { state: 'waiting_for_person' }, null, 'lost', false],
];

for (const [when, over, words, claim, can] of PICKS) {
  test(`findings are ${can ? '' : 'not '}ticked for the agent of a run when ${when}`, () => {
    assert.equal(canPickFindings({ standing: standing(over), ended: null }, words, claim), can);
  });
}

const DRAFT = filledWith([['text', 'And the label.']]);
const WAITS = { key: 'w-1', text: 'Keep the button.', forReviewer: null };

test('findings go to the agent only as far as a message holds, with what stands in the form and what waits', () => {
  const room = LONGEST - Array.from(withFindings('And the label.', textOfFindings([picked(4, 0, { text: text('') })])).trimEnd()).length - 1;
  /** @param {number} more @param {Parameters<typeof findingsOutlook>[0]['words']} [words] */
  const why = (more, words = null) => findingsOutlook({ words, typed: DRAFT, picked: [picked(4, 0, { text: text('x'.repeat(room + more)) })] }).why;
  assert.equal(why(0), '');
  assert.match(why(1), /^This is 1 character longer than what is said at once\. Untick some/);
  assert.match(why(0, WAITS), /^This is 18 characters longer/, 'the findings are added to what waits');
});

test('findings are not added to a request for a review: they would go to the reviewer', () => {
  const { why } = findingsOutlook({ words: { ...WAITS, forReviewer: { agents: null } }, typed: DRAFT, picked: [picked(4, 0)] });
  assert.match(why, /^Your request for a review waits/);
});
