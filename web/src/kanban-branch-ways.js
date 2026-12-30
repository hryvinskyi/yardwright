// @ts-check
/**
 * What can be done at the branch of a run, by how the run stands, its pull request, and how the two went
 * apart. Pure: the window only draws it.
 */

import { hasOldYw, isOpen } from './kanban-control.js';
import { driftOf } from './kanban-drift.js';
import { GO_ON } from './kanban-moves.js';
import { mayAsk } from './kanban-next-steps.js';
import { isAtWork } from './kanban-runs.js';
import { ownRun } from './kanban-whose.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-control.js').Known} Known */

/**
 * One thing to do: a request with a form of its own, or showing which files conflict.
 * @typedef {{ label: string, request: 'publish' | 'retarget' | 'go-on-from' | 'bring-in-base' | 'resume' } | { label: string, shows: 'conflicts' }} BranchWay
 */

/** Whether a run was asked for something that is still to be done. @param {Pick<Known, 'orders'>} control @param {string | undefined} run */
const isAsked = ({ orders }, run) => orders.some((order) => order.run === run && isOpen(order));

/**
 * Whether the base of the run's branch got something that the branch does not have, or nobody measured
 * whether it did. What stands on other branches of the item is not the run's.
 * @param {Pick<Item, 'branches'>} item
 */
const mayBeBehind = ({ branches }) => {
  const apart = branches.find(({ ofRun }) => ofRun)?.apart ?? null;
  return apart === null || apart.behind > 0;
};

/** Whether the run of a card is still to go back, and does nothing else at its branch before that. @param {Pick<Item, 'runs'>} item @param {Card} card */
const goesBackFirst = (item, { run }) => run !== null && driftOf(item, run.run)?.goesBack === true;

/**
 * Whether the viewer has a run that can bring the base in, and was asked for nothing that is still to be done.
 * @param {Pick<Item, 'runs'>} item
 * @param {Card} card
 * @param {Pick<Known, 'orders'>} control
 */
export const canBringBaseIn = (item, card, control) => mayAsk(card, 'bring_in_base') && !isAsked(control, card.run?.run) && !goesBackFirst(item, card);

/**
 * Whether the viewer has reason to have the base brought in, and a run that can do that.
 * @param {Pick<Item, 'branches' | 'runs'>} item
 * @param {Card | null} card
 * @param {Pick<Known, 'orders'>} control
 * @returns {boolean}
 */
export const mayBringBaseIn = (item, card, control) => card !== null && canBringBaseIn(item, card, control) && mayBeBehind(item);

/**
 * What can be done at the branch of the viewer's run: what the run cannot go on without stands first, and
 * of that a target that was changed on GitHub, since the pull request takes nothing of the run before that is
 * settled. No other target is offered until then, for the same reason. A run that is still to go back is offered
 * that alone, and only where it can do it.
 * @param {Pick<Item, 'branches' | 'pullRequests' | 'runs'>} item
 * @param {Card | null} card
 * @param {Known} control
 * @returns {readonly BranchWay[]}
 */
export function branchWays(item, card, control) {
  const run = card === null ? null : ownRun(card);
  if (card === null || run === null || !isAtWork(run.standing)) {
    return [];
  }
  const isNew = !hasOldYw(control, run);
  const isWaiting = mayAsk(card, 'publish');
  const takes = isNew && isWaiting && !isAsked(control, run.run);
  const drift = driftOf(item, run.run);
  const goesBack = goesBackFirst(item, card);
  const isFree = takes && !goesBack;
  const pulls = item.pullRequests.filter(({ state }) => state === 'open');
  const mayConflict = pulls.length > 0 && (pulls.some(({ conflicts }) => conflicts) || (isWaiting && mayBeBehind(item)));
  /** @type {readonly (readonly [boolean, BranchWay])[]} */
  const ways = [
    [takes && goesBack && drift?.target === null && drift.head === null && !drift.withoutFiles, { label: GO_ON.label, request: 'resume' }],
    [isFree && typeof drift?.target === 'string', { label: tr('Go on with that target…'), request: 'retarget' }],
    [isFree && typeof drift?.head === 'string', { label: tr('Go on from your commits…'), request: 'go-on-from' }],
    [isFree && drift?.unpublished === true, { label: tr('Publish the work it left…'), request: 'publish' }],
    [mayBringBaseIn(item, card, control), { label: tr('Bring the base in…'), request: 'bring-in-base' }],
    [isNew && mayConflict, { label: tr('Which files conflict…'), shows: 'conflicts' }],
    [isFree && typeof drift?.target !== 'string', { label: tr('Change its target…'), request: 'retarget' }],
  ];
  return ways.flatMap(([isPossible, way]) => (isPossible ? [way] : []));
}

/** Whether there is anything to say of how a run and its pull request went apart. @param {import('./kanban-drift.js').Drift | null} drift */
const isApart = (drift) => drift !== null && (drift.target !== null || drift.head !== null || drift.unpublished || drift.goesBack);

/**
 * Whether there is something to do at the branch of the viewer's run, or to say of how its pull request went
 * apart from it. While a run works there is often only the second.
 * @param {Parameters<typeof branchWays>[0]} item
 * @param {Card | null} card
 * @param {Known} control
 * @returns {boolean}
 */
export function hasSomethingAtRun(item, card, control) {
  const run = card === null ? null : ownRun(card);
  return run !== null && (isApart(driftOf(item, run.run)) || branchWays(item, card, control).length > 0);
}
