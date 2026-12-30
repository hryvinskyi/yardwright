// @ts-check
/**
 * What a card tells of a request the viewer made of a machine: which request it tells of, in which
 * words, and whether it can be taken back. Pure: nothing here reads or draws.
 */

import { wasForReview } from './kanban-card-work.js';
import { LISTEN, isOpen } from './kanban-control.js';
import { isAtWork, isHeldUp } from './kanban-runs.js';
import { ownRun } from './kanban-whose.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-control.js').Control} Control */
/** @typedef {import('./kanban-control.js').Order} Order */
/** @typedef {import('./kanban-control.js').OrderKind} OrderKind */
/** @typedef {import('./kanban-control.js').OrderStanding} OrderStanding */

/**
 * Whether a request is about the run on a card that still goes on.
 * @param {Order} order
 * @param {Card} card
 * @returns {boolean}
 */
const isOfRun = (order, { run }) => run !== null && order.run === run.run && isAtWork(run.standing);

/**
 * Whether a card tells of a request, by what was asked for. A start tells nothing once its run is on
 * the card; one that came to nothing tells nothing either once somebody claimed the item or a later run
 * of the viewer's is on it, unless it may have begun, or was for the pull request that the viewer has in
 * review and no run is at work on the item. Going on, once it came to nothing, is no news of a run that
 * goes on all the same.
 * @type {Readonly<Record<OrderKind, (order: Order, card: Card) => boolean>>}
 */
const TELLS = Object.freeze({
  start: (order, card) => order.item === card.id && card.done === null
    && (order.run === null || order.run !== card.run?.run)
    && (isOpen(order) || order.standing === 'unheard' || (card.claim === null && ownRun(card) === null) || wasForReview(card, order)),
  stop: isOfRun,
  resume: (order, card) => isOfRun(order, card)
    && (isOpen(order) || card.run?.tended !== 'carried' || isHeldUp(card.run.standing)),
  bring_in_base: isOfRun,
  publish: isOfRun,
  retarget: isOfRun,
  go_on_from: isOfRun,
});

/**
 * The request a card tells of: the last one made of those that are about it.
 * @param {Card} card
 * @param {Control} control
 * @returns {Order | null}
 */
export const orderOn = (card, { orders }) => orders.find((order) => TELLS[order.kind](order, card)) ?? null;

/**
 * How a request stands, told apart where the words differ: one that waits says whether its machine
 * listens, can carry it out and has room for it.
 * @typedef {'going' | 'unable' | 'full' | 'deaf' | Exclude<OrderStanding, 'waiting' | 'taken'>} Situation
 */

/**
 * @param {Order} order
 * @param {Control} control
 * @returns {Situation}
 */
function situationOf({ standing, kind, listener, why }, { machines }) {
  if (standing !== 'waiting') {
    return standing === 'taken' ? 'going' : standing;
  }
  const asked = machines.find((one) => one.listener === listener);
  if (asked === undefined) {
    return 'deaf';
  }
  if (why !== null) {
    return 'unable';
  }
  return asked.room === 0 && kind !== 'stop' ? 'full' : 'going';
}

/** @type {Readonly<Record<OrderKind, (host: string) => string>>} */
const GOING = Object.freeze({
  start: (host) => tr('Starts on {host}', { host }),
  stop: () => tr('Stops…'),
  resume: () => tr('Goes on…'),
  bring_in_base: () => tr('Brings the base in…'),
  publish: () => tr('Publishes what the run left…'),
  retarget: () => tr('Changes the target…'),
  go_on_from: () => tr('Goes on from the new commits…'),
});

/** What the person needs to know beside a request that is carried out. @type {Readonly<Partial<Record<OrderKind, string>>>} */
const MEANWHILE = Object.freeze({
  retarget: tr('Checks on GitHub that are tied to its target run with the next commit, not when the target changes.'),
});

/** @type {Readonly<Record<OrderKind, string>>} */
const DID_NOT = Object.freeze({
  start: tr('Did not start'),
  stop: tr('Did not stop'),
  resume: tr('Did not go on'),
  bring_in_base: tr('Did not bring the base in'),
  publish: tr('Did not publish it'),
  retarget: tr('Did not change the target'),
  go_on_from: tr('Did not go on from the new commits'),
});

/**
 * What is said of a request in each situation, how it is drawn, what else the person needs to know,
 * and the words of taking it away, where it can be.
 * @typedef {object} OrderLine
 * @property {import('./kanban-runs.js').Label} label
 * @property {string | null} note
 * @property {string | null} command what to run on the machine
 * @property {string | null} undo
 */

/** @type {Readonly<Record<Situation, (order: Order) => OrderLine>>} */
const LINES = Object.freeze({
  going: ({ kind, host, standing }) => ({
    label: { words: GOING[kind](host), drawn: 'dot', tone: 'working' },
    note: MEANWHILE[kind] ?? null,
    command: null,
    undo: standing === 'waiting' ? tr('Take it back') : null,
  }),
  unable: ({ host, why }) => ({
    label: { words: tr('Waits: {host} cannot do it yet', { host }), drawn: 'tag', tone: 'warn' },
    note: why,
    command: null,
    undo: tr('Take it back'),
  }),
  full: ({ host }) => ({
    label: { words: tr('Waits: {host} has no room', { host }), drawn: 'tag', tone: 'plain' },
    note: null,
    command: null,
    undo: tr('Take it back'),
  }),
  deaf: ({ host }) => ({
    label: { words: tr('Waits: {host} does not listen', { host }), drawn: 'tag', tone: 'warn' },
    note: tr('To have it listen, run there:'),
    command: LISTEN,
    undo: tr('Take it back'),
  }),
  refused: ({ kind, why }) => ({
    label: { words: DID_NOT[kind], drawn: 'tag', tone: 'bad' },
    note: why,
    command: null,
    undo: tr('Put away'),
  }),
  lapsed: ({ host }) => ({
    label: { words: tr('{host} did not take it', { host }), drawn: 'tag', tone: 'warn' },
    note: null,
    command: null,
    undo: tr('Put away'),
  }),
  unheard: ({ host }) => ({
    label: { words: tr('{host} said nothing', { host }), drawn: 'tag', tone: 'warn' },
    note: tr('It may have begun. Look at {host} first.', { host }),
    command: null,
    undo: tr('Put away'),
  }),
});

/**
 * What is said of a request.
 * @param {Order} order
 * @param {Control} control
 * @returns {OrderLine}
 */
export const orderLine = (order, control) => LINES[situationOf(order, control)](order);
