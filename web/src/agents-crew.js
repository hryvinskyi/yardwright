// @ts-check
/**
 * Who works in the project: one agent for each item with a managed run, named after the item, with
 * the place its work puts it in. While another agent reviews the work, that one stands beside it.
 * Made from the cards of the board alone, so both screens say the same of a run. Pure.
 */

import { nameOf, numberOf } from './agent-names.js';
import {
  decision, hasRun, isLeftToPerson, isMine, isSilent, isStuck, reasonText, waitOn, workLabel,
} from './kanban-card-work.js';
import { SILENT, UNDECIDED, isAtWork } from './kanban-runs.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-cards.js').RunTag} RunTag */

/** Where an agent is: at a desk, by the checks, at the review, with its person, or at rest. @typedef {'working' | 'checks' | 'review' | 'needs_you' | 'resting'} Place */

/** What an agent waits for: an answer, a look at its work, or a way out of a stop. @typedef {'answer' | 'look' | 'help'} Want */

/**
 * An agent at a task.
 * @typedef {object} Agent
 * @property {string} key names it among the others for good
 * @property {number} item
 * @property {string} name
 * @property {number} colour 1 to 6
 * @property {Place} place
 * @property {Want | null} wants `null` for one at work, and for one whose question is answered until its
 *   run reads the answer
 * @property {boolean} silent whether it stands still because its machine is gone: nothing was heard of
 *   its work for long, and the work is not finished
 * @property {boolean} calls whether it waits for the viewer
 * @property {boolean} reviewed whether another agent reviews its work now
 * @property {boolean} mine whether the viewer runs it
 * @property {import('./kanban-references.js').Person | null} owner
 * @property {Card} card
 * @property {RunTag | null} run `null` when its machine told nothing of it
 * @property {Date | null} started
 */

/** How many colours the agents wear. */
const COLOURS = 6;

/** The places in the order a person cares about them. @type {readonly Place[]} */
export const PLACES = Object.freeze(['needs_you', 'working', 'checks', 'review', 'resting']);

/** The places where something is done without a person. @type {ReadonlySet<Place>} */
const BUSY = new Set(/** @type {const} */ (['working', 'checks', 'review']));

/** Where the column of a card whose run goes on puts its agent. @type {Readonly<Record<import('./kanban-cards.js').ColumnId, Place>>} */
const OF_COLUMN = Object.freeze({
  ready: 'working',
  waiting: 'working',
  working: 'working',
  checks: 'checks',
  review: 'review',
  needs_you: 'needs_you',
  qa: 'resting',
  history: 'resting',
});

/** The ends of a run after which its person decides what comes next. @type {ReadonlySet<import('./kanban-runs.js').RunState>} */
const LEFT_OPEN = new Set(/** @type {const} */ (['failed', 'rejected']));

/** Whether the work on a card is finished as far as its agent goes: it is checked, or done. @param {Card} card */
const isFinished = ({ column }) => OF_COLUMN[column] === 'resting';

/** Whether nothing more happens in the run on a card. @param {Card} card */
const isOver = ({ run }) => run !== null && !isAtWork(run.standing);

/**
 * Whether what the last check left to a person is all there is to say of an agent: its work is finished,
 * nobody holds its item any more, or its run is over.
 * @param {Card} card
 */
const waitsAfterCheck = (card) => isLeftToPerson(card) && (card.claim === null || isFinished(card) || isOver(card));

/** @param {Card} card @returns {Place} */
function placeOf(card) {
  const { column, run } = card;
  if (isLeftToPerson(card)) {
    return 'needs_you';
  }
  if (isFinished(card)) {
    return 'resting';
  }
  if (run !== null && !isAtWork(run.standing)) {
    return LEFT_OPEN.has(run.standing.state) ? 'needs_you' : 'resting';
  }
  return isStuck(card) || waitOn(card) !== null ? 'needs_you' : OF_COLUMN[column];
}

/** What a run that waits for its person wants of them. */
const ASKS = Object.freeze({ waiting_for_answer: 'answer', waiting_for_person: 'look', decision: 'help' });

/**
 * What an agent that is with its person wants of them; one that neither asks nor shows its work, or that
 * waits with what the check of its work left to decide, needs a way out. Whether a question is answered
 * is told of the viewer's own runs alone.
 * @param {Card} card
 * @returns {Want | null}
 */
function wantOf(card) {
  const wait = isFinished(card) || isStuck(card) || waitsAfterCheck(card) ? null : waitOn(card);
  const want = wait === null ? 'help' : ASKS[wait];
  return want === 'answer' && isMine(card) && !card.question ? null : want;
}

/**
 * How the work of an agent stands, in the words of its card. In place of what a silent one was at,
 * which the card says too, it is that nothing is heard of it. Once the agent has nothing more to do, it is
 * what the check of its work came to, while that is so or somebody has to decide about it.
 * @param {Agent} agent
 * @returns {import('./kanban-runs.js').Label}
 */
export function labelOf({ silent, card }) {
  if (silent) {
    return SILENT;
  }
  const { qa } = card;
  const isChecked = isFinished(card) && qa?.standing === 'current';
  return qa !== null && (isChecked || waitsAfterCheck(card)) ? qa.label : workLabel(card);
}

/**
 * What a person has to decide before the work of an agent goes on, in the words of its card; `null` when
 * nothing waits for a decision.
 * @param {Agent} agent
 * @returns {string | null}
 */
export function whyOf(agent) {
  if (agent.place !== 'needs_you') {
    return null;
  }
  const { card } = agent;
  const hold = isLeftToPerson(card) || labelOf(agent) === UNDECIDED ? decision(card) : null;
  return hold === null ? null : tr('It {why}', { why: reasonText({ kind: 'hold', hold, question: false }) });
}

/**
 * The colours the agents wear: each keeps the one it had, and a new one takes the colour fewest of
 * the others wear, the oldest item first, so that the page read again shows everybody as before.
 * @param {ReadonlyMap<number, number>} before by item
 * @param {readonly number[]} items
 * @returns {ReadonlyMap<number, number>}
 */
function coloursOf(before, items) {
  /** @type {Map<number, number>} */
  const worn = new Map(items.flatMap((item) => {
    const colour = before.get(item);
    return colour === undefined ? [] : [[item, colour]];
  }));
  for (const item of [...items].sort((a, b) => a - b)) {
    if (!worn.has(item)) {
      const by = (/** @type {number} */ colour) => [...worn.values()].filter((one) => one === colour).length;
      const choices = Array.from({ length: COLOURS }, (_, step) => 1 + ((item + step) % COLOURS));
      worn.set(item, choices.reduce((best, colour) => (by(colour) < by(best) ? colour : best)));
    }
  }
  return worn;
}

/**
 * The names of the agents by item. Of several tasks that give one name, the oldest keeps it and the
 * others carry their numbers, or all that their ticket is called where two numbers are the same. Every
 * card counts, one that no agent works on too: so an agent keeps its name when another one starts, or
 * is done.
 * @param {readonly Card[]} cards
 * @returns {ReadonlyMap<number, string>}
 */
export function namesOf(cards) {
  /** @type {Map<number, string>} */
  const names = new Map();
  /** @type {Set<string>} */
  const taken = new Set();
  for (const { id, title, ticket: { label } } of [...cards].sort((a, b) => a.id - b.id)) {
    const plain = nameOf(title, label);
    const name = [plain, `${plain} ${numberOf(label)}`].find((one) => !taken.has(one)) ?? `${plain} ${label}`;
    names.set(id, name);
    taken.add(name);
  }
  return names;
}

/**
 * What the agent of one item is called, on the board or not.
 * @param {readonly Card[]} cards the cards of the board
 * @param {Pick<Card, 'id' | 'title' | 'ticket'>} item
 * @returns {string}
 */
export const nameOn = (cards, { id, title, ticket }) => namesOf(cards).get(id) ?? nameOf(title, ticket.label);

/**
 * The agents of the project: those that wait for a person first, then by how far their work got.
 * @param {readonly Card[]} cards
 * @param {readonly Agent[]} before the agents as they were, whose colours stay
 * @returns {readonly Agent[]}
 */
export function crewOf(cards, before) {
  const at = cards.filter(hasRun);
  const names = namesOf(cards);
  const colours = coloursOf(new Map(before.map(({ item, colour }) => [item, colour])), at.map(({ id }) => id));
  return at
    .map((card) => {
      const { id, run, claim } = card;
      const place = placeOf(card);
      const wants = place === 'needs_you' ? wantOf(card) : null;
      const mine = isMine(card);
      return {
        key: `item-${id}`,
        item: id,
        name: names.get(id) ?? '',
        colour: colours.get(id) ?? 1,
        place,
        wants,
        silent: place === 'needs_you' && !isFinished(card) && isSilent(card),
        calls: mine && wants !== null,
        reviewed: place === 'review' && run?.standing.state === 'reviewing',
        mine,
        owner: claim?.holder ?? run?.runner?.holder ?? null,
        card,
        run,
        started: run?.started ?? claim?.since ?? null,
      };
    })
    .sort((a, b) => PLACES.indexOf(a.place) - PLACES.indexOf(b.place));
}

/**
 * How many agents do something now, and how many wait for the viewer.
 * @param {readonly Agent[]} crew
 * @returns {{ busy: number, waiting: number }}
 */
export const talliesOf = (crew) => ({
  busy: crew.filter(({ place }) => BUSY.has(place)).length,
  waiting: crew.filter(({ calls }) => calls).length,
});
