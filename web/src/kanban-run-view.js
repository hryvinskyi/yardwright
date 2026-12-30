// @ts-check
/**
 * The managed runs of an item, in its window: where each stands, whose it is, why it stopped, the way
 * to what its agent did, what an earlier one changed, and what the viewer's machine was asked for last.
 */

import { hasOldYw, tending } from './kanban-control.js';
import { branchOf } from './kanban-delete-work.js';
import { mayAsk } from './kanban-next-steps.js';
import { orderOn } from './kanban-orders.js';
import { OrderView } from './kanban-order-view.js';
import { Anchor, Block, RunLine, When } from './kanban-parts.js';
import { pathOf } from './kanban-paths.js';
import { hasAgentAtWork, isAtWork, isHeldUp, isLeftLying } from './kanban-runs.js';
import { newestTold } from './kanban-story.js';
import { RunKept } from './kanban-run-kept.js';
import { likePicked } from './kanban-start-like.js';
import { FoldedStory } from './kanban-story-view.js';
import { named } from './kanban-machine-view.js';
import { MoreMenu } from './more-menu.js';
import { h } from './preact.js';
import { tr, trCount, trOf, trWith } from './translate.js';

/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-item.js').Run} Run */

/** @typedef {import('./kanban-control.js').Known} Known */

/**
 * How the viewer's run goes on that stands still. The command is for one whose machine cannot be asked
 * from here.
 * @param {{ run: Run, control: Known }} props
 */
function GoesOn({ run, control }) {
  const tended = tending(control, run);
  if (isHeldUp(run.standing)) {
    return h('p', { class: 'dim' }, tended === 'unknown'
      ? [tr('Settle the cause, then have it go on there:'), ' ', h('span', { class: 'mono run__command' }, `yw run resume ${run.run}`)]
      : tr('Settle the cause, then have it go on.'));
  }
  return isLeftLying(run.standing, tended)
    ? h('p', { class: 'dim' }, tr('Its work stopped on {host}, as after a restart. Have it go on, or stop it.', { host: named(run.machine?.host ?? null) }))
    : null;
}

/**
 * Why a run stopped, and how it goes on, for the member who runs it.
 * @param {{ run: Run, control: Known }} props
 */
export const RunWhy = ({ run, control }) => [
  run.reason === null ? null : h('p', { class: 'run__why' }, run.reason),
  run.mine ? h(GoesOn, { run, control }) : null,
];

/**
 * The way to the steps of a run, for the member who runs it.
 * @param {{ kanban: import('./kanban-store.js').Kanban, item: number, run: Run, control: Known }} props
 */
function ToSteps({ kanban, item, run, control }) {
  if (run.steps === 'removed') {
    return h('span', { class: 'faint' }, tr('Its steps are no longer kept.'));
  }
  return !run.mine || (run.steps === 'none' && !isAtWork(run.standing))
    ? null
    : h(Anchor, {
      link: { href: pathOf({ item, part: { run: run.run, helper: null } }), outside: false },
      open: kanban.open,
      class: 'mini',
      children: hasAgentAtWork(run.standing, tending(control, run)) ? tr('What the agent does') : tr('What the agent did'),
    });
}

/**
 * What else can be done with a run of the viewer's that is over: another one with its machine, its agents and
 * its place, while the item is free, and deleting what it left there.
 * @param {{ kanban: import('./kanban-store.js').Kanban, card: import('./kanban-cards.js').Card | null, run: Run, control: Known }} props
 */
function OverMore({ kanban, card, run, control }) {
  const isOver = !isAtWork(run.standing);
  const { deletion } = kanban;
  return h(MoreMenu, {
    label: tr('Actions for {name}', { name: run.name ?? tr('run {run}', { run: run.run }) }),
    entries: [
      ...(isOver && card !== null && mayAsk(card, 'start')
        ? [{ label: tr('Start another like it…'), run: () => kanban.ask('claim', card.id, likePicked(run.run)) }]
        : []),
      ...(isOver && !hasOldYw(control, run)
        ? [{
          label: tr('Delete its work…'),
          run: () => deletion.open({ run: run.run, name: run.name ?? run.run, host: run.machine?.host ?? null, branch: branchOf(run.began) }),
        }]
        : []),
    ],
  });
}

/**
 * A run of the item. Its story is folded in the row, unless the window tells it above the runs.
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   item: Item,
 *   card: import('./kanban-cards.js').Card | null,
 *   run: Run,
 *   control: Known,
 *   writable: boolean,
 *   now: Date,
 * }} props
 */
const RunRow = ({ kanban, item, item: { id, runs, pullRequests }, card, run, control, writable, now }) => h(
  'li',
  { class: 'run' },
  run.name === null ? null : h('b', { class: 'row__name' }, run.name),
  h('span', { class: 'run__line' }, h(RunLine, { run: run.standing, tended: tending(control, run) }), h(ToSteps, { kanban, item: id, run, control })),
  h(RunWhy, { run, control }),
  h(
    'span',
    { class: 'faint row__more' },
    h('span', { class: 'mono' }, run.run),
    ` · ${run.mine ? trOf('a run', 'yours') : run.holder.handle} · `,
    trWith('started {time}', { time: h(When, { at: run.started, now }) }),
    run.ended === null ? null : [' · ', trWith('ended {time}', { time: h(When, { at: run.ended, now }) })],
  ),
  run.mine ? h(RunKept, { kanban, item, run, writable, more: h(OverMore, { kanban, card, run, control }) }) : null,
  run.story === null || run === newestTold(runs)
    ? null
    : h(FoldedStory, { story: run.story, pullRequests, open: kanban.open }),
);

/**
 * The runs of the item, the latest in sight and the earlier ones folded, under what a machine of the
 * viewer's was asked for last.
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   item: Item,
 *   card: import('./kanban-cards.js').Card | null,
 *   control: Known,
 *   writable: boolean,
 *   now: Date,
 * }} props
 */
export function Runs({ kanban, item, card, control, writable, now }) {
  const [latest, ...earlier] = item.runs;
  /** @param {Run} run */
  const row = (run) => h(RunRow, { key: run.run, kanban, item, card, run, control, writable, now });
  const order = card === null ? null : orderOn(card, control);
  return latest === undefined && order === null
    ? null
    : h(Block, {
      title: tr('Run'),
      children: [
        card === null || order === null ? null : h(OrderView, { key: order.id, kanban, card, order, control, writable }),
        latest === undefined ? null : h('ul', { class: 'rowlist' }, row(latest)),
        earlier.length === 0
          ? null
          : h(
            'details',
            { class: 'more-facts' },
            h('summary', {}, trCount('{count} earlier run', '{count} earlier runs', earlier.length)),
            h('ul', { class: 'rowlist' }, earlier.map(row)),
          ),
      ],
    });
}
