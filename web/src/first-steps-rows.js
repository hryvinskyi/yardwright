// @ts-check
/**
 * The steps that lead a new member to their first run: which of them the server says were taken, what
 * holds up the agents on a machine that listens, and what the card says of each. A step that was taken is
 * told by its name alone; any other says what to run, or where to go. Pure.
 */

import { LISTEN, lack } from './kanban-control.js';
import { LACKING } from './kanban-start.js';
import { list, nullable, oneOf, oneWay, record, text } from './shape.js';
import { tr } from './translate.js';

/** @typedef {'signed_in' | 'listens' | 'agent_ready' | 'pull_request'} Step */

/**
 * Why no run on a machine would come to a pull request: it lacks what opens one, none of its agents can
 * work, or it does not say which it has.
 * @typedef {{ kind: 'lacks', lack: import('./kanban-control.js').Lack } | { kind: 'no_agent', why: string } | { kind: 'untold' }} Hindrance
 */

/** @typedef {{ host: string, because: Hindrance }} Unready */

/**
 * How far the viewer is: the steps they took, and a machine of theirs that listens now with no agent
 * ready there.
 * @typedef {{ taken: readonly Step[], unready: Unready | null }} Way
 */

/**
 * How a step is taken: a command for the terminal, a link to where it is taken or told of, or both.
 * @typedef {object} How
 * @property {string} says
 * @property {string} [command]
 * @property {{ words: string, to: string }} [link]
 */

/** A step on the card; one that was taken needs no `how`. @typedef {{ id: string, title: string, how: How | null }} Row */

/** The steps the server tells of, in the order they are taken. @type {readonly Step[]} */
const STEPS = Object.freeze(['signed_in', 'listens', 'agent_ready', 'pull_request']);

/** @type {import('./shape.js').Parse<Hindrance>} */
const hindrance = oneWay(/** @type {Record<string, (rest: unknown, path: string) => Hindrance>} */ ({
  lacks: (rest, path) => ({ kind: 'lacks', lack: lack(rest, path) }),
  no_agent: (rest, path) => ({ kind: 'no_agent', why: text(rest, path) }),
  untold: () => ({ kind: 'untold' }),
}));

/** @type {import('./shape.js').Parse<Unready>} */
const unready = (value, path) => {
  const raw = record(value, path);
  return { host: text(raw.host, `${path}.host`), because: hindrance(raw.because, `${path}.because`) };
};

/** @param {unknown} body @returns {Way} */
export function parseWay(body) {
  const raw = record(body, '$');
  return { taken: list(oneOf(STEPS))(raw.taken, '$.taken'), unready: nullable(unready)(raw.unready, '$.unready') };
}

/** Whether no run of the viewer had a pull request yet, whichever steps led to it. @param {Way} way */
export const goesOn = ({ taken }) => !taken.includes('pull_request');

/** What the settings say of the machines. */
const YOUR_MACHINES = Object.freeze({ words: tr('See your machines'), to: '/ui/settings#settings-machines' });

/**
 * What to do where no agent is ready, by what stands in the way.
 * @param {Unready} unready
 * @returns {How}
 */
function readyThere({ host, because }) {
  if (because.kind === 'no_agent') {
    return { says: tr('{host} listens. {why} To see all that is wrong, run there:', { host, why: because.why }), command: 'yw run preflight', link: YOUR_MACHINES };
  }
  if (because.kind === 'untold') {
    return { says: tr('{host} listens, but its yw does not say which agents it has. Update it there, then have it listen again:', { host }), command: 'yw self-update' };
  }
  const { says, remedy } = LACKING[because.lack];
  return { says: tr('{host} listens, but {says}. {words}', { host, says, words: remedy.words }), command: remedy.command };
}

/**
 * What the card says of the steps the server tells of.
 * @param {Way} way
 * @param {string} install where it is told how to install yw
 * @returns {readonly Row[]}
 */
export function serverRows({ taken, unready: held }, install) {
  /** @type {Readonly<Record<Step, { title: string, how: How }>>} */
  const steps = {
    signed_in: {
      title: tr('Sign in on your computer'),
      how: { says: tr('Install yw, then run this in a checkout of the project. It asks for your token.'), command: 'yw login', link: { words: tr('How to install yw'), to: install } },
    },
    listens: {
      title: tr('Have your computer listen'),
      how: { says: tr('Runs are then started and steered from these pages. Leave it open in the same checkout:'), command: LISTEN },
    },
    agent_ready: {
      title: tr('Have an agent ready there'),
      how: held === null ? { says: tr('Once a computer of yours listens, this says what is missing on it.') } : readyThere(held),
    },
    pull_request: {
      title: tr('Take a run to a pull request'),
      how: { says: tr('Open an item on the board and have your agents work on it.'), link: { words: tr('Open the board'), to: '/ui/kanban' } },
    },
  };
  return STEPS.map((step) => ({ id: step, title: steps[step].title, how: taken.includes(step) ? null : steps[step].how }));
}

/**
 * What the card says of what is chosen in this browser.
 * @param {{ hasEditor: boolean, isCalled: boolean }} chosen `isCalled`: whether this tab calls the person,
 *   with a sound
 * @returns {readonly Row[]}
 */
export const browserRows = ({ hasEditor, isCalled }) => [
  {
    id: 'editor',
    title: tr('Choose your editor'),
    how: hasEditor ? null : { says: tr('The files of a run open in it.'), link: { words: tr('Choose an editor'), to: '/ui/settings#settings-editor' } },
  },
  {
    id: 'alerts',
    title: tr('Hear when a run needs you'),
    how: isCalled ? null : { says: tr('Alerts and their sound are set for each tab.'), link: { words: tr('Turn on alerts'), to: '/ui/settings#settings-alerts' } },
  },
];
