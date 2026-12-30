// @ts-check
/**
 * What a person can do by `/` while they write to the agent of a run: one record for each action, with what
 * its row says and what it opens. Whether it can be done is read from what its button is drawn by. Pure.
 */

import { clockText } from './clock-text.js';
import { answerAt } from './kanban-back-words.js';
import { tr } from './translate.js';

/** @typedef {import('./offer-list.js').Row} Row */
/** @typedef {import('./kanban-turns.js').Place} Place */

/**
 * What the actions are judged by, and what they open.
 * @typedef {object} TellNow
 * @property {import('./kanban-tell-wish.js').Choice | null} choice who goes on and in which session; `null`
 *   where nothing of that goes with the words
 * @property {import('./kanban-back.js').BackAsk | null} back from where the run can go back
 * @property {import('./kanban-turns.js').Turns} run
 * @property {readonly import('./kanban-steps.js').Step[]} steps those that are read
 * @property {Date} now
 * @property {(part: import('./kanban-tell-wish.js').ChoicePart) => void} choose opens the choices at this part
 * @property {(() => void) | null} askReview `null` while no review can be asked for
 * @property {(place: Place) => void} goBack asks what to do instead from there
 */

/**
 * What an action opens: a form or a choice at once, or a list of its own to take from.
 * @typedef {{ act: () => void } | { list: () => { label: string, rows: readonly Row[] } }} Opens
 */

/**
 * @typedef {object} Command
 * @property {string} name
 * @property {string} says what it does, in a sentence
 * @property {(now: TellNow) => Opens | null} opens `null` while it cannot be done
 */

/** How many rows of two lines the list shows without being scrolled. */
const IN_SIGHT = 8;

/**
 * The row of a place to go back to. An answer that is not read yet has its moment alone.
 * @param {{ place: Place, at: Date }} known
 * @param {TellNow} now
 * @returns {Row}
 */
function placeRow({ place, at }, { run, steps, now, goBack }) {
  const name = clockText(at, now);
  const under = place.kind === 'return' ? tr('Where it was before you went back') : answerAt(run, place, steps);
  return {
    key: `${place.kind} ${place.number}`,
    name,
    under,
    isWhole: false,
    label: under === '' ? name : `${name}. ${under}`,
    words: '',
    act: () => goBack(place),
    goesOn: false,
  };
}

/**
 * The last places to go back to, the newest first.
 * @param {Extract<import('./kanban-back.js').BackAsk, { kind: 'can' }>} ask
 * @param {TellNow} now
 * @returns {readonly Row[]}
 */
function placesOf({ turns, returns }, now) {
  /** @param {Place['kind']} kind @param {ReadonlySet<number>} offered @param {readonly { number: number, at: Date }[]} all */
  const known = (kind, offered, all) => all.flatMap(({ number, at }) => (offered.has(number) ? [{ place: { kind, number }, at }] : []));
  return [...known('turn', turns, now.run.turns), ...known('return', returns, now.run.returns)]
    .sort((one, other) => other.at.getTime() - one.at.getTime())
    .slice(0, IN_SIGHT)
    .map((place) => placeRow(place, now));
}

/** The actions, in the order they are offered. @type {readonly Command[]} */
const COMMANDS = Object.freeze([
  {
    name: 'new',
    says: tr('Choose whether the agent goes on in a new session.'),
    opens: ({ choice, choose }) => (choice === null || choice.session === null || choice.session.fixed ? null : { act: () => choose('session') }),
  },
  {
    name: 'agent',
    says: tr('Choose which agent goes on.'),
    opens: ({ choice, choose }) => (choice?.agents?.rows.some(({ out, on }) => !out && !on) === true ? { act: () => choose('agents') } : null),
  },
  {
    name: 'back',
    says: tr('Choose an earlier answer to go back to.'),
    opens: (now) => {
      const { back } = now;
      return back?.kind === 'can' ? { list: () => ({ label: tr('Where to go back to'), rows: placesOf(back, now) }) } : null;
    },
  },
  {
    name: 'review',
    says: tr('Ask another agent to look at the pull request.'),
    opens: ({ askReview }) => (askReview === null ? null : { act: askReview }),
  },
]);

/** @param {Command} command @param {Opens} opens @returns {Row} */
const commandRow = ({ name, says }, opens) => ({
  key: name,
  name: `/${name}`,
  under: says,
  isWhole: true,
  label: `/${name}. ${says}`,
  // The name of one with a list of its own stays in the field: that list is what the name then means.
  ...('act' in opens ? { words: '', act: opens.act, goesOn: false } : { words: `/${name} `, act: null, goesOn: true }),
});

/**
 * What is offered for what a person typed after the sign: the actions whose names begin so and that can be
 * done now, or, behind the whole name of one that has a list of its own, that list.
 * @param {string} typed
 * @param {TellNow} now
 * @returns {{ label: string, rows: readonly Row[] }}
 */
export function tellOffer(typed, now) {
  const sought = typed.toLowerCase();
  const can = COMMANDS.flatMap((command) => {
    const opens = command.opens(now);
    return opens === null ? [] : [{ command, opens }];
  });
  const named = can.find(({ command }) => sought === `${command.name} `)?.opens;
  return named !== undefined && 'list' in named
    ? named.list()
    : {
      label: tr('What you can do now'),
      rows: can.filter(({ command }) => command.name.startsWith(sought)).map(({ command, opens }) => commandRow(command, opens)),
    };
}
