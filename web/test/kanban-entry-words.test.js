import assert from 'node:assert/strict';
import { test } from 'node:test';

import { refusalWords, reviewWords } from '../src/kanban-entry-words.js';
import { text } from './kanban-sample.js';

const COMMANDS = { href: '/ui/settings#settings-machines', outside: false };

/** @typedef {import('../src/kanban-steps.js').Refusal} Refusal */
/** @typedef {import('../src/kanban-steps.js').Review} Review */

test('what was refused says how later runs may be allowed it, that no setting allows it, or nothing where nobody knows', () => {
  const said = (/** @type {Refusal} */ refused, /** @type {typeof COMMANDS | null} */ commands) => refusalWords(refused, commands).map((piece) => piece.text).join('');
  assert.equal(
    said('can_allow', COMMANDS),
    'Nobody can allow one action while the agent works. Once this run is over, add the command in “Commands…” of this machine, and later runs may use it.',
  );
  assert.equal(
    said('can_allow', null),
    'Nobody can allow one action while the agent works. Once this run is over, add the command to “commands” in the run settings on this machine, and later runs may use it.',
  );
  assert.equal(said('never', COMMANDS), 'No setting allows this.');
  assert.equal(said('unknown', COMMANDS), '');
});

test('of a refusal only the name of the form leads anywhere, and only where the machine takes changes from here', () => {
  const links = (/** @type {typeof COMMANDS | null} */ commands) => refusalWords('can_allow', commands).filter(({ link }) => link !== null);
  assert.deepEqual(links(COMMANDS), [{ text: '“Commands…”', link: COMMANDS }]);
  assert.deepEqual(links(null), []);
});

test('a review says what was decided, that nothing was found only where nothing was, and how many findings are missing', () => {
  const findings = [{ path: 'src/round.rs', line: 12, text: text('It rounds twice') }];
  const said = (/** @type {Partial<Review>} */ over) => reviewWords({ decision: 'approve', findings: [], leftOut: 0, onRequest: null, ...over });
  assert.deepEqual(said({}), { decided: 'Approved. It found nothing to change.', missing: null });
  assert.deepEqual(said({ findings }), { decided: 'Approved', missing: null });
  assert.deepEqual(said({ leftOut: 1 }), { decided: 'Approved', missing: '1 more is not kept here.' });
  assert.deepEqual(said({ decision: 'revise', findings, leftOut: 3 }), { decided: 'Asked for changes', missing: '3 more are not kept here.' });
});
