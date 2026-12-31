// @ts-check
/**
 * What the viewer's own machines do for the board (`GET /ui/api/run-control`), parsed: which of them
 * listen, what each was asked to do — start a run of an item, stop one, or have it go on — and how
 * that stands, and what a machine says of a run. Pure: nothing here reads or draws.
 */

import { askedWith } from './kanban-began.js';
import { count, flag, id, list, nullable, oneOf, record, text } from './shape.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-cards.js').RunTag} RunTag */

/**
 * An agent as a machine names it: its program, and the model and the effort it is told to use, `null`
 * for the program's own.
 * @typedef {{ program: string, model: string | null, effort: string | null }} Agent
 */

/**
 * The two agents a run can be started with: those a profile names, or, under no name, those of a run
 * that names none. While no run can work with them it says why. Where nobody reviews the work,
 * `unreviewed` says why, or is `null` when no run there has a review.
 * @typedef {{ profile: string | null, does: Agent, reviews: Agent | null, unreviewed: string | null, why: null }
 *   | { profile: string | null, does: null, reviews: null, unreviewed: null, why: string }} Pair
 */

/**
 * An order of steps a run can be asked to follow, by its name: with its title, or, while no run can
 * follow it, with why. A run by one that is `answerOnly` ends with an answer and opens no pull request.
 * @typedef {{ name: string, title: string, why: null, answerOnly: boolean } | { name: string, title: null, why: string, answerOnly: boolean }} Pipeline
 */

/**
 * A checkout on one of the viewer's machines that listens for what is asked on the board.
 * @typedef {object} Machine
 * @property {string} listener the checkout, which a request names
 * @property {string} id the machine, as its runs name it
 * @property {string} host
 * @property {string} repository
 * @property {number} room how many more runs it takes now
 * @property {readonly string[]} resting the runs of that machine that no process carries
 * @property {readonly Lack[]} lacks what it lacks to open the pull request of a run; one that opens none can start
 *   there all the same
 * @property {readonly Pair[]} agents those a run can be started with, the ones under no name first; none
 *   when the machine does not say
 * @property {readonly Pipeline[]} pipelines those the machine names, by name; none when it does not say
 * @property {boolean} showsSetup whether it can be asked how its runs work, and to have them work otherwise
 * @property {boolean} takesCommands whether whoever has the code of its terminal reads and changes the
 *   commands of its runs
 * @property {boolean} namesFiles whether it can be asked for the names of its files
 * @property {boolean} beginsFrom whether it can begin a run from a pull request or from another run, and tell from which
 * @property {boolean} endsAndChecks whether it can be asked to listen no more, and, by whoever has its code, to look
 *   itself over
 * @property {boolean} keepsCandidates whether it can be asked about its candidates, and to check and publish them
 * @property {string | null} version of its yw; `null` when that does not say
 * @property {string | null} newerVersion the one that this server recommends, where that is newer
 */

/**
 * What a machine can lack to open a pull request: the program that talks to the forge, or its sign-in.
 * @typedef {'forge_tool' | 'forge_sign_in'} Lack
 */

/**
 * What a machine is asked to do. A run that waits for its person publishes what it kept, has its pull
 * request go into another branch, or goes on from commits that others pushed.
 * @typedef {'start' | 'stop' | 'resume' | 'bring_in_base' | 'publish' | 'retarget' | 'go_on_from'} OrderKind
 */

/**
 * How a request stands: it waits for its machine; the machine took it; the machine refused it; no
 * machine took it in time; or the machine took it and never said what came of it.
 * @typedef {'waiting' | 'taken' | 'refused' | 'lapsed' | 'unheard'} OrderStanding
 */

/**
 * A request the viewer made of a machine.
 * @typedef {object} Order
 * @property {number} id
 * @property {OrderKind} kind
 * @property {number} item
 * @property {string | null} run the run it is about; for a start, the one it began, once it was taken
 * @property {string} listener the checkout that was asked
 * @property {string} host
 * @property {OrderStanding} standing
 * @property {string | null} why why the machine refused it, in its own words; of one that waits, why its
 *   machine cannot carry it out yet
 * @property {import('./kanban-began.js').Asked | null} asked what a start was asked for with; `null` for any other
 *   request, and when the server does not tell
 */

/** @typedef {{ machines: readonly Machine[], orders: readonly Order[] }} Control */

/**
 * What the page knows of the machines: as last read, and whether that read is the last one made.
 * @typedef {Control & { status: 'reading' | 'shown' | 'failed' }} Known
 */

/** @type {Readonly<Known>} */
export const NOT_KNOWN = Object.freeze({ status: 'reading', machines: [], orders: [] });

/** The command that has a checkout listen for what is asked on the board. */
export const LISTEN = 'yw run listen';

/** The command that has a checkout take commands from the browser as well. */
export const LISTEN_FOR_COMMANDS = `${LISTEN} --commands-from-browser`;

/** @type {readonly OrderKind[]} */
const KINDS = ['start', 'stop', 'resume', 'bring_in_base', 'publish', 'retarget', 'go_on_from'];

/** @type {readonly OrderStanding[]} */
const STANDINGS = ['waiting', 'taken', 'refused', 'lapsed', 'unheard'];

/** @type {import('./shape.js').Parse<Lack>} */
export const lack = oneOf(['forge_tool', 'forge_sign_in']);

/** @type {import('./shape.js').Parse<Agent>} */
export const agent = (value, path) => {
  const raw = record(value, path);
  return {
    program: text(raw.program, `${path}.program`),
    model: nullable(text)(raw.model, `${path}.model`),
    effort: nullable(text)(raw.effort, `${path}.effort`),
  };
};

/** @type {import('./shape.js').Parse<Pair>} */
const pair = (value, path) => {
  const raw = record(value, path);
  const profile = nullable(text)(raw.profile, `${path}.profile`);
  const why = nullable(text)(raw.why, `${path}.why`);
  return why === null
    ? {
      profile,
      does: agent(raw.implementer, `${path}.implementer`),
      reviews: nullable(agent)(raw.reviewer, `${path}.reviewer`),
      unreviewed: nullable(text)(raw.unreviewed, `${path}.unreviewed`),
      why,
    }
    : { profile, does: null, reviews: null, unreviewed: null, why };
};

/** @type {import('./shape.js').Parse<Pipeline>} */
const pipeline = (value, path) => {
  const raw = record(value, path);
  const name = text(raw.name, `${path}.name`);
  const why = nullable(text)(raw.why, `${path}.why`);
  const answerOnly = flag(raw.answer_only, `${path}.answer_only`);
  return why === null ? { name, title: text(raw.title, `${path}.title`), why, answerOnly } : { name, title: null, why, answerOnly };
};

/** @type {import('./shape.js').Parse<Machine>} */
const machine = (value, path) => {
  const raw = record(value, path);
  return {
    listener: text(raw.listener, `${path}.listener`),
    id: text(raw.machine, `${path}.machine`),
    host: text(raw.host, `${path}.host`),
    repository: text(raw.repository, `${path}.repository`),
    room: count(raw.room, `${path}.room`),
    resting: list(text)(raw.resting, `${path}.resting`),
    lacks: list(lack)(raw.lacks, `${path}.lacks`),
    agents: list(pair)(raw.agents, `${path}.agents`),
    pipelines: list(pipeline)(raw.pipelines, `${path}.pipelines`),
    showsSetup: flag(raw.shows_setup, `${path}.shows_setup`),
    takesCommands: flag(raw.takes_commands, `${path}.takes_commands`),
    namesFiles: flag(raw.names_files, `${path}.names_files`),
    beginsFrom: flag(raw.begins_from, `${path}.begins_from`),
    endsAndChecks: flag(raw.ends_and_checks, `${path}.ends_and_checks`),
    keepsCandidates: flag(raw.keeps_candidates, `${path}.keeps_candidates`),
    version: nullable(text)(raw.version, `${path}.version`),
    newerVersion: nullable(text)(raw.newer_version, `${path}.newer_version`),
  };
};

/** @type {import('./shape.js').Parse<Order>} */
const order = (value, path) => {
  const raw = record(value, path);
  return {
    id: id(raw.id, `${path}.id`),
    kind: oneOf(KINDS)(raw.kind, `${path}.kind`),
    item: id(raw.item, `${path}.item`),
    run: nullable(text)(raw.run, `${path}.run`),
    listener: text(raw.listener, `${path}.listener`),
    host: text(raw.host, `${path}.host`),
    standing: oneOf(STANDINGS)(raw.standing, `${path}.standing`),
    why: nullable(text)(raw.why, `${path}.why`),
    asked: nullable(askedWith)(raw.asked, `${path}.asked`),
  };
};

/**
 * The machines and the requests an answer holds, the request made last first.
 * @param {unknown} body the parsed JSON
 * @returns {Control}
 * @throws {import('./shape.js').ContractError} when the answer is not of their shape
 */
export function parseControl(body) {
  const raw = record(body, '$');
  return {
    machines: list(machine)(raw.listeners, '$.listeners'),
    orders: list(order)(raw.orders, '$.orders'),
  };
}

/**
 * Whether something may still come of a request by itself.
 * @param {Order} order
 * @returns {boolean}
 */
export const isOpen = ({ standing }) => standing === 'waiting' || standing === 'taken';

/**
 * What the machine of a run says of it.
 * @param {Control} control
 * @param {Pick<RunTag, 'run' | 'machine'>} run
 * @returns {import('./kanban-runs.js').Tended}
 */
export function tending({ machines }, { run, machine: works }) {
  const there = machines.filter((one) => one.id === works?.id);
  if (there.length === 0) {
    return 'unknown';
  }
  return there.some(({ resting }) => resting.includes(run)) ? 'resting' : 'carried';
}

/** What is said of a machine whose yw cannot do what is asked for. @param {Pick<Machine, 'host'>} machine */
export const tooOld = ({ host }) => tr('The yw on {host} is too old for this. Update it there and start {LISTEN} again.', { host, LISTEN });

/**
 * Whether the machine of a run listens and is known to have a yw that can neither begin a run from a pull
 * request nor be asked for what came with that. Of one that does not listen nobody can say.
 * @param {Known} known
 * @param {Pick<RunTag, 'machine'>} run
 * @returns {boolean}
 */
export function hasOldYw({ status, machines }, { machine: works }) {
  const there = machines.filter((one) => one.id === works?.id);
  return status === 'shown' && there.length > 0 && !there.some(({ beginsFrom }) => beginsFrom);
}

/**
 * The checkout to ask for the branches that the pull request of a run can go into. A machine that listens for
 * several repositories does not say in which of them the run works, so none is asked then.
 * @param {Known} known
 * @param {Pick<RunTag, 'machine'> | null} run
 * @returns {Machine | null}
 */
export function branchesFrom({ machines }, run) {
  const there = machines.filter((one) => one.id === run?.machine?.id && one.beginsFrom);
  const [first] = there;
  return first !== undefined && there.every(({ repository }) => repository === first.repository) ? first : null;
}

/**
 * Whether the commands of a run are changed from the browser: its machine listens, and takes that.
 * @param {Control} control
 * @param {Pick<RunTag, 'machine'>} run
 * @returns {boolean}
 */
export const takesCommandsOf = ({ machines }, { machine: works }) =>
  machines.some((one) => one.id === works?.id && one.takesCommands);

/**
 * The cards, each run on them with what its machine says of it.
 * @param {readonly Card[]} cards
 * @param {Control} control
 * @returns {readonly Card[]}
 */
export const withTending = (cards, control) =>
  cards.map((card) => (card.run === null ? card : { ...card, run: { ...card.run, tended: tending(control, card.run) } }));
