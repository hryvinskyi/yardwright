// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { ConflictsView } from '../src/kanban-conflicts-view.js';
import { NOTHING_HEARD } from '../src/kanban-output-feed.js';
import { OutputView } from '../src/kanban-output-view.js';
import { RunWays } from '../src/kanban-run-forms.js';
import { showing } from './kanban-harness.js';
import { RUN, itemRun } from './kanban-sample.js';

/** @typedef {{ type: string, props: Readonly<Record<string, unknown>>, words: string }} Drawn */

/**
 * What parts without state of their own draw: each element with the words in it, those inside it first.
 * @param {unknown} what
 * @returns {{ words: string, elements: readonly Drawn[] }}
 */
function drawnOf(what) {
  if (Array.isArray(what)) {
    const parts = what.map(drawnOf);
    return { words: parts.map(({ words }) => words).join(''), elements: parts.flatMap(({ elements }) => elements) };
  }
  if (typeof what === 'string' || typeof what === 'number') {
    return { words: String(what), elements: [] };
  }
  if (typeof what !== 'object' || what === null || !('type' in what) || !('props' in what)) {
    return { words: '', elements: [] };
  }
  const { type } = what;
  const props = /** @type {Readonly<Record<string, unknown>>} */ (what.props);
  if (typeof type === 'function') {
    return drawnOf(type(props));
  }
  const { words, elements } = drawnOf(props.children);
  return { words, elements: [...elements, { type: String(type), props, words }] };
}

const HIDDEN = 'fix/\u202eround';
const SHOWN = 'fix/[U+202E]round';

test('a command to run on another machine shows the signs of a name that a person would not see', () => {
  const { words } = drawnOf(RunWays({ ways: [{ words: 'Or do it there yourself:', command: `yw run retarget ${RUN} --base '${HIDDEN}'` }] }));
  assert.equal(words, `Or do it there yourself: yw run retarget ${RUN} --base '${SHOWN}'`);
});

/** @param {Partial<Parameters<typeof ConflictsView>[0]>} over */
const conflicts = (over) => drawnOf(ConflictsView({
  run: RUN,
  host: 'alice-mac',
  told: { run: RUN, status: 'shown', says: null, answer: { standing: 'unnamed' } },
  names: { branch: HIDDEN, base: 'main' },
  waits: true,
  bring: null,
  look: () => {},
  copy: () => {},
  ...over,
}));

test('the commands that settle conflicts by hand show such signs too, and are copied as they are', () => {
  /** @type {string[]} */
  const copied = [];
  const { elements } = conflicts({ copy: (text) => copied.push(text) });
  const push = elements.filter(({ type }) => type === 'code').at(-1)?.words;
  assert.equal(push, `git push origin 'HEAD:refs/heads/${SHOWN}'`);
  const press = elements.filter(({ type, words }) => type === 'button' && words === 'Copy').at(-1)?.props.onClick;
  assert.ok(typeof press === 'function');
  press();
  assert.deepEqual(copied, [`git push origin 'HEAD:refs/heads/${HIDDEN}'`]);
});

test('conflicts that cannot be asked about say that an older yw does not know the command, and that the session ended', () => {
  const says = (/** @type {'nobody' | 'signed-out' | 'cut-off'} */ status) => conflicts({ told: { run: RUN, status, says: null, answer: null } }).elements
    .find(({ props }) => props.role === 'status')?.words;
  assert.match(says('nobody') ?? '', new RegExp(`yw run conflicts ${RUN} tells the same\\. An older yw has to be updated first\\.`));
  assert.deepEqual([says('signed-out'), says('cut-off')], ['Your session ended.', 'Your session ended.']);
});

test('outputs that the server refuses to ask for say why in its words', async () => {
  const { kanban } = await showing([]);
  const { words } = drawnOf(OutputView({
    kanban,
    item: 7,
    run: itemRun(),
    isAtWork: false,
    state: { ...NOTHING_HEARD, status: 'refused', says: 'Reload the page.' },
    wrap: false,
    turnWrap: () => {},
    copy: () => {},
    now: new Date('2026-03-01T12:00:00Z'),
  }));
  assert.equal(words, 'What the programs printed is not told nowReload the page.');
});
