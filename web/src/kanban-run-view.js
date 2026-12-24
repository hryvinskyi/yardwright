// @ts-check
/**
 * The managed runs of an item, in its window: where each stands, whose it is, why it stopped, and the
 * way to what its agent did.
 */

import { pathOf } from './kanban-filter.js';
import { Anchor, Block, RunLine, When, plural } from './kanban-parts.js';
import { SETTLE_FIRST, hasAgentAtWork, isAtWork, isHeldUp, resumeCommand } from './kanban-runs.js';
import { h } from './preact.js';

/** @typedef {import('./kanban-item.js').Run} Run */

/**
 * Why a run stopped, and how it goes on, for the member who runs it.
 * @param {{ run: Run }} props
 */
export const RunWhy = ({ run }) => [
  run.reason === null ? null : h('p', { class: 'run__why' }, run.reason),
  run.mine && isHeldUp(run.standing)
    ? h('p', { class: 'dim' }, SETTLE_FIRST, h('span', { class: 'mono run__command' }, resumeCommand(run.run)))
    : null,
];

/**
 * The way to the steps of a run, for the member who runs it.
 * @param {{ kanban: import('./kanban-store.js').Kanban, item: number, run: Run }} props
 */
function ToSteps({ kanban, item, run }) {
  if (run.steps === 'removed') {
    return h('span', { class: 'faint' }, 'Its steps are no longer kept.');
  }
  return !run.mine || (run.steps === 'none' && !isAtWork(run.standing))
    ? null
    : h(Anchor, {
      link: { href: pathOf({ item, session: { run: run.run, helper: null } }), outside: false },
      open: kanban.open,
      class: 'mini',
      children: hasAgentAtWork(run.standing) ? 'What the agent does' : 'What the agent did',
    });
}

/** @param {{ kanban: import('./kanban-store.js').Kanban, item: number, run: Run, now: Date }} props */
const RunRow = ({ kanban, item, run, now }) => h(
  'li',
  { class: 'run' },
  h('span', { class: 'run__line' }, h(RunLine, { run: run.standing }), h(ToSteps, { kanban, item, run })),
  h(RunWhy, { run }),
  h(
    'span',
    { class: 'faint row__more' },
    h('span', { class: 'mono' }, run.run),
    ` · ${run.mine ? 'yours' : run.holder.handle} · started `,
    h(When, { at: run.started, now }),
    run.ended === null ? null : [' · ended ', h(When, { at: run.ended, now })],
  ),
);

/**
 * The runs of the item, the latest in sight and the earlier ones folded.
 * @param {{ kanban: import('./kanban-store.js').Kanban, item: import('./kanban-item.js').Item, now: Date }} props
 */
export function Runs({ kanban, item: { id, runs }, now }) {
  const [latest, ...earlier] = runs;
  /** @param {Run} run */
  const row = (run) => h(RunRow, { key: run.run, kanban, item: id, run, now });
  return latest === undefined
    ? null
    : h(Block, {
      title: 'Run',
      children: [
        h('ul', { class: 'rowlist' }, row(latest)),
        earlier.length === 0
          ? null
          : h(
            'details',
            { class: 'more-facts' },
            h('summary', {}, plural(earlier.length, 'earlier run')),
            h('ul', { class: 'rowlist' }, earlier.map(row)),
          ),
      ],
    });
}
