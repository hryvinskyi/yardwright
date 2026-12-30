// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { branchOf, createDeletion, deletionWords } from '../src/kanban-delete-work.js';
import { parseAnswer } from '../src/kanban-machine-answer.js';
import { RUN } from './kanban-sample.js';
import { machineOf } from './machine-by-hand.js';

/** @typedef {import('../src/kanban-machine-answer.js').Deletion} Deletion */
/** @typedef {import('../src/kanban-delete-work.js').Doomed} Doomed */

const TIP = 'c'.repeat(40);

/** @param {Partial<Doomed>} [over] @returns {Doomed} */
const doomed = (over = {}) => ({ run: RUN, name: RUN, host: 'alice-mac', branch: 'goes', ...over });

/** What the machine says of a deletion. @param {unknown} deletion @returns {import('../src/kanban-machine.js').Heard} */
const told = (deletion) => {
  const answer = parseAnswer({ answer: { deletion } });
  assert.ok(answer?.kind === 'deletion');
  return { kind: 'answered', answer };
};

const only = (/** @type {number} */ more) => ({ standing: 'only_here', tip: TIP, commits: [{ commit: 'd'.repeat(40), title: 'Round up' }, { commit: TIP, title: 'Say why' }], more });

/** The dialog of a deletion, over a machine that the test answers for. */
function opened() {
  const there = machineOf();
  /** @type {string[]} */
  const said = [];
  const deletion = createDeletion({ ...there.deps, onChange: () => {}, say: (words) => said.push(words) });
  deletion.open(doomed());
  const words = () => {
    const { of, told: now } = deletion.known();
    assert.ok(of !== null);
    return deletionWords(of, now);
  };
  return { ...there, deletion, said, words };
}

test('what goes and what stays is told before anything is asked, by whether the run made its branch', () => {
  const goes = (/** @type {Doomed['branch']} */ branch) => deletionWords(doomed({ branch }), createDeletion({ ...machineOf().deps, onChange: () => {}, say: () => {} }).known().told).goes;
  assert.match(goes('goes'), /its working trees, what its programs printed, and its local branch\.$/);
  assert.match(goes('stays'), /its working trees and what its programs printed\. Its branch stays/);
  assert.match(goes('unknown'), /and its local branch, unless the run went on in a pull request/);
});

test('only a run that went on in a pull request leaves its branch, and of a run that tells nothing of its start that is not known', () => {
  const began = { base: null, profile: null, from: null };
  assert.deepEqual([
    branchOf({ ...began, from: { kind: 'pull', pr: 'acme/widgets#12', way: 'go_on' } }),
    branchOf({ ...began, from: { kind: 'pull', pr: 'acme/widgets#12', way: 'beside' } }),
    branchOf(began),
    branchOf(null),
  ], ['stays', 'goes', 'goes', 'unknown']);
});

test('commits that are nowhere else go only once the person agreed to them, up to the one that was shown', async () => {
  const { deletion, wants, hears, words, said } = opened();
  assert.equal(words().send, 'Delete its work');
  deletion.send();
  assert.notEqual(words().stops, null, 'nothing is asked twice');
  await hears(told(only(1)));
  assert.deepEqual([words().send, words().stops, words().more], ['Delete these 3 commits too', null, 'and 1 more']);
  assert.deepEqual(words().commits.map(({ title }) => title), ['Round up', 'Say why']);
  deletion.send();
  assert.deepEqual(wants(), [{ want: 'delete_work' }, { want: 'delete_work', loses: TIP }]);
  await hears(told({ standing: 'deleted' }));
  assert.deepEqual([deletion.known().of, said], [null, [`The work of ${RUN} is deleted.`]]);
});

test('one commit that is nowhere else is told as one', async () => {
  const { deletion, hears, words } = opened();
  deletion.send();
  await hears(told({ ...only(0), commits: [{ commit: TIP, title: 'Say why' }] }));
  assert.equal(words().send, 'Delete this commit too');
});

test('a machine that is at it is asked on for the same, and told of as working', async () => {
  const { deletion, wants, hears, ring, waits, words } = opened();
  deletion.send();
  await hears(told({ standing: 'deleting' }));
  assert.match(words().stops ?? '', /^Deleting it on alice-mac/);
  assert.deepEqual(waits(), [1000]);
  await ring();
  assert.deepEqual(wants(), [{ want: 'delete_work' }, { want: 'delete_work' }]);
});

test('a server that is busy while the machine is at it is no sign that nothing began', async () => {
  const { deletion, hears, ring, words } = opened();
  deletion.send();
  await hears({ kind: 'busy' });
  assert.equal(words().note, 'The server was busy with another change. Ask again.');
  deletion.send();
  await hears(told({ standing: 'deleting' }));
  await ring();
  await hears({ kind: 'busy' });
  assert.deepEqual([words().note, words().stops], [
    'The server was busy with another change. What alice-mac began goes on there. Ask again to see how far it is.', null,
  ]);
});

test('work that stays says why in the words of its machine, and can be asked for again', async () => {
  const { deletion, hears, words } = opened();
  deletion.send();
  await hears(told({ standing: 'kept', why: 'A tree holds changes that are in no commit.' }));
  assert.deepEqual([words().note, words().stops, words().send], ['Its work was not deleted. A tree holds changes that are in no commit.', null, 'Delete its work']);
});

test('a deletion without an answer is asked for again by the person alone, with what they agreed to', async () => {
  const { deletion, wants, hears, waits, words } = opened();
  deletion.send();
  await hears(told(only(0)));
  deletion.send();
  await hears({ kind: 'silent' });
  assert.deepEqual([waits(), words().stops], [[], null]);
  assert.match(words().note ?? '', /goes on with what is left/);
  deletion.send();
  assert.deepEqual(wants().at(-1), { want: 'delete_work', loses: TIP });
});

test('a deletion that was asked for while the page was hidden is asked for again by the person alone, until its machine said that it is at it', async () => {
  const { deletion, hears, ring, waits, words } = opened();
  deletion.send();
  await hears({ kind: 'given-up' });
  assert.deepEqual([waits(), words().stops, words().note], [
    [],
    null,
    'This page was hidden before alice-mac answered, and it may have begun. If you ask again, it goes on with what is left.',
  ]);
  deletion.send();
  await hears(told({ standing: 'deleting' }));
  await ring();
  await hears({ kind: 'given-up' });
  assert.deepEqual(waits(), [1000], 'it is only looked at how far it is');
});

test('once the session ended the dialog says what became of the ask, and leads to signing in', async () => {
  const { deletion, hears, words, seen, ring } = opened();
  deletion.send();
  await hears({ kind: 'signed-out' });
  assert.deepEqual([words().note, words().stops, words().signsIn, seen.signedOut], ['Your session ended, so nothing was asked.', null, true, 1]);
  deletion.send();
  await hears({ kind: 'cut-off' });
  assert.equal(words().note, 'Your session ended before alice-mac answered, and it may have begun. If you ask again, it goes on with what is left.');
  deletion.send();
  await hears(told({ standing: 'deleting' }));
  await ring();
  await hears({ kind: 'signed-out' });
  assert.deepEqual([words().note, words().signsIn], ['Your session ended. What alice-mac began goes on there.', true]);
});

test('a machine that does not listen is named with the command, which an older yw does not know', async () => {
  const { deletion, hears, words } = opened();
  deletion.send();
  await hears({ kind: 'nobody' });
  assert.deepEqual([words().signsIn, words().ways.at(-1)], [
    false,
    { words: 'Or do it there yourself. An older yw has to be updated first:', command: `yw run delete ${RUN}` },
  ]);
});

test('what the server refuses to ask is told in its words, and closing the dialog leaves nothing asked', async () => {
  const { deletion, asks, hears, words } = opened();
  deletion.send();
  await hears({ kind: 'refused', says: 'acme/widgets#12 of the run is open.' });
  assert.equal(words().note, 'acme/widgets#12 of the run is open.');
  deletion.send();
  deletion.close();
  assert.deepEqual([asks.at(-1)?.signal.aborted, deletion.known().of], [true, null]);
});
