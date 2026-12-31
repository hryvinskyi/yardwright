// @ts-check
/**
 * What the form of a request about a run may ask of its machine: what comes of it, why it cannot be
 * asked for now, and what to run on that machine instead. Pure: the form only draws it.
 */

import { runToAsk } from './kanban-card-work.js';
import { LISTEN, hasOldYw, isOpen, tending, tooOld } from './kanban-control.js';
import { canGoOn, canStop, isAtWork, isHeldUp, isWithPeople } from './kanban-runs.js';
import { quoted } from './shell-words.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-control.js').Control} Control */
/** @typedef {import('./kanban-control.js').OrderKind} OrderKind */
/** @typedef {import('./kanban-control.js').Known} Known */
/** @typedef {import('./kanban-cards.js').RunTag} RunTag */

/** What is asked of the machine of a run. @typedef {Exclude<OrderKind, 'start'>} RunAsking */

/**
 * What a request names beside the run, as far as the form knows it: the branch its pull request is to go into,
 * `isThere` when it goes there on GitHub already, or the commit that the run is to go on from.
 * @typedef {{ base?: string, isThere?: boolean, head?: string }} Given
 */

/**
 * What the form of a request about a run has to say.
 * @typedef {object} RunAsk
 * @property {string | null} host the machine the run works on
 * @property {string} says what comes of it
 * @property {string | null} stops why it cannot be asked for now
 * @property {readonly { words: string, command: string }[]} ways what to run on that machine instead
 */

/**
 * What becomes of a run that is stopped. A claim the person made themselves stays theirs. The card does not
 * say whether the run opened the pull request that is there, so both are said.
 * @param {Card} card
 * @param {RunTag} run
 * @returns {string}
 */
function afterStop({ claim, pulls: [first] }, { standing: { state } }) {
  if (state === 'waiting_for_ci') {
    return tr('The run ends. Its pull request stays, and the card waits for you.');
  }
  if (claim === null) {
    return tr('The run ends. It has not claimed the item yet.');
  }
  if (first?.state === 'open') {
    const left = tr('What is under way stops, and the work stays on its branch. The pull request of the run waits for you again.');
    return claim.byRun ? `${left} ${tr('A run that opened none releases its claim.')}` : left;
  }
  return claim.byRun
    ? tr('The agent stops. Its work stays on its branch, and its claim is released.')
    : tr('The agent stops. Its work stays on its branch.');
}

/**
 * What comes of each request about a run.
 * @type {Readonly<Record<RunAsking, (card: Card, run: RunTag, given: Given) => string>>}
 */
const SAYS = Object.freeze({
  stop: afterStop,
  resume: (_, { standing }) => {
    if (isWithPeople(standing)) {
      return tr('It goes on with what you told it, or with the review or the return you asked for, in the same pull request.');
    }
    return isHeldUp(standing)
      ? tr('It goes on from where it stopped. Settle what held it up first.')
      : tr('It goes on from where it stopped.');
  },
  bring_in_base: () => tr('The base is merged into the branch of its pull request. The agent settles the conflicts, and the checks and the review run again.'),
  publish: () => tr('What the run left is checked and reviewed first. Then it goes into its pull request. If either refuses it, the pull request stays as it is.'),
  retarget: (_, __, { isThere = false }) => (isThere
    ? tr('The new target is merged into the branch, and the checks and the review run again. Then the run keeps to that target.')
    : tr('The new target is merged into the branch, and the checks and the review run again. The pull request is changed on GitHub last. If anything fails before that, it goes where it went.')),
  go_on_from: () => tr('The checks and the review run on that commit first. Then the run goes on from it.'),
});

/** Why a run whose pull request does not wait for the person is not asked for something about it. */
const NOT_WAITING = tr('This can be asked only while its pull request waits for you.');

/** @param {Card} _ @param {RunTag} run */
const onlyWaiting = (_, { standing }) => (isWithPeople(standing) ? null : NOT_WAITING);

/**
 * Why a run cannot be asked for this where it stands; `null` when it can.
 * @type {Readonly<Record<RunAsking, (card: Card, run: RunTag) => string | null>>}
 */
const STANDS_IN_THE_WAY = Object.freeze({
  stop: (_, { standing }) => {
    if (canStop(standing)) {
      return null;
    }
    return standing.state === 'publishing'
      ? tr('It opens its pull request now and cannot be stopped.')
      : tr('Its work is done, and its pull request waits for you.');
  },
  resume: ({ claim }, run) => (isWithPeople(run.standing) || canGoOn(run, claim?.silent === true)
    ? null
    : tr('It is at work already.')),
  bring_in_base: (_, { standing }) => (isWithPeople(standing)
    ? null
    : tr('It has its branch. The base is brought in only while its pull request waits for you.')),
  publish: onlyWaiting,
  retarget: onlyWaiting,
  go_on_from: onlyWaiting,
});

/** A name in a command, or what stands for it while none is known. @param {string | undefined} name @param {string} place */
const worded = (name, place) => (name === undefined || name === '' ? place : quoted(name));

/** The command of each request about a run. @type {Readonly<Record<RunAsking, (run: string, given: Given) => string>>} */
const COMMANDS = Object.freeze({
  stop: (run) => `yw run stop ${run}`,
  resume: (run) => `yw run resume ${run}`,
  bring_in_base: (run) => `yw run bring-in-base ${run}`,
  publish: (run) => `yw run publish ${run}`,
  retarget: (run, { base }) => `yw run retarget ${run} --base ${worded(base, '<branch>')}`,
  go_on_from: (run, { head }) => `yw run go-on-from ${run} ${worded(head, '<commit>')}`,
});

/** What is said beside a command that came to yw later than the others. */
export const OLDER_YW = tr('An older yw has to be updated first');

/** What a machine with an old yw cannot be asked for. @type {ReadonlySet<RunAsking>} */
const NEEDS_NEW = new Set(/** @type {const} */ (['publish', 'retarget', 'go_on_from']));

/** What is said before the command of a request. @param {RunAsking} kind @param {string} words */
const before = (kind, words) => `${words}${NEEDS_NEW.has(kind) ? `. ${OLDER_YW}` : ''}:`;

/**
 * Why a machine that listens cannot be asked for this now, for what it was asked before.
 * @param {RunAsking} kind
 * @param {string} run
 * @param {Control} control
 * @returns {string | null}
 */
function askedBefore(kind, run, { orders }) {
  const open = orders.filter((order) => order.run === run && isOpen(order));
  const same = open.find((order) => order.kind === kind);
  if (same !== undefined) {
    return tr('{host} is asked already.', { host: same.host });
  }
  const stop = open.find((order) => order.kind === 'stop');
  return stop === undefined ? null : tr('You asked {host} to stop it. Take that back first.', { host: stop.host });
}

/**
 * Why nothing can be asked of a machine while it is not known to listen.
 * @type {Readonly<Record<Known['status'], (host: string) => string>>}
 */
const UNHEARD_OF = Object.freeze({
  reading: (host) => tr('Looking whether {host} listens…', { host }),
  shown: (host) => tr('{host} does not listen now.', { host }),
  failed: (host) => tr('Whether {host} listens is not known now.', { host }),
});

/**
 * What the form of a request has to say about the run it was opened for, whatever became of that run
 * and its card meanwhile.
 * @param {RunAsking} kind
 * @param {Card | null} card
 * @param {string} key the run
 * @param {Known} known
 * @param {Given} [given]
 * @returns {RunAsk}
 */
export function runAsk(kind, card, key, known, given = {}) {
  if (card !== null && card.done !== null) {
    return { host: null, says: '', stops: tr('The item is completed, so its run is asked for nothing more.'), ways: [] };
  }
  const run = card === null ? null : runToAsk(card);
  if (card === null || run?.run !== key) {
    return { host: null, says: '', stops: tr('That run is over, or it has no claim on the item any more.'), ways: [] };
  }
  if (!isAtWork(run.standing)) {
    return { host: null, says: '', stops: tr('That run is over already.'), ways: [] };
  }
  const host = run.machine?.host ?? null;
  const says = SAYS[kind](card, run, given);
  const inTheWay = STANDS_IN_THE_WAY[kind](card, run);
  if (inTheWay !== null) {
    return { host, says: '', stops: inTheWay, ways: [] };
  }
  const command = COMMANDS[kind](key, given);
  if (run.machine === null) {
    return {
      host,
      says,
      stops: tr('The run did not say which machine it works on, so none can be asked.'),
      ways: [{ words: before(kind, tr('Run this on the machine it works on')), command }],
    };
  }
  if (known.status !== 'shown' || tending(known, run) === 'unknown') {
    return {
      host,
      says,
      stops: UNHEARD_OF[known.status](run.machine.host),
      ways: [
        ...(known.status === 'shown' ? [{ words: tr('To ask it from here, run there:'), command: LISTEN }] : []),
        { words: before(kind, tr('Or do it there yourself')), command },
      ],
    };
  }
  if (NEEDS_NEW.has(kind) && hasOldYw(known, run)) {
    return { host, says, stops: tooOld(run.machine), ways: [] };
  }
  return { host, says, stops: askedBefore(kind, key, known), ways: [] };
}
