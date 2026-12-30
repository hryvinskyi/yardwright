// @ts-check
/**
 * Starting a run like one that is over: what a run was started with, parsed; what the form of a start opens
 * with when it is opened for such a run or for a pull request; and what of it is gone by now. Pure.
 */

import { fitsPipeline } from './kanban-pipelines.js';
import { AT_BASE, pullAt, tooOld } from './kanban-start-point.js';
import { settle } from './kanban-start.js';
import { id, nullable, oneOf, oneWay, record, text } from './shape.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-item.js').Run} Run */
/** @typedef {import('./kanban-start.js').Chosen} Chosen */
/** @typedef {import('./kanban-start.js').Offer} Offer */
/** @typedef {import('./kanban-start-point.js').Point} Point */

/**
 * What a run was started with. `null` stands for what its machine was left to decide, and for a run that
 * began from its base. In a pull request a run went on, on the branch that was there, or it began `beside` it with
 * a branch of its own.
 * @typedef {object} Began
 * @property {string | null} base
 * @property {string | null} profile
 * @property {{ kind: 'pull', number: number, way: 'go_on' | 'beside' } | { kind: 'run', run: string } | null} from
 */

const WAYS = Object.freeze(/** @type {const} */ (['go_on', 'beside']));

/** @type {import('./shape.js').Parse<Began['from']>} */
const from = oneWay(/** @type {Readonly<Record<string, import('./shape.js').Parse<NonNullable<Began['from']>>>>} */ ({
  pull: (value, path) => {
    const raw = record(value, path);
    return { kind: 'pull', number: id(raw.number, `${path}.number`), way: oneOf(WAYS)(raw.way, `${path}.way`) };
  },
  run: (value, path) => ({ kind: 'run', run: text(value, path) }),
}));

/** @type {import('./shape.js').Parse<Began>} */
export const beganWith = (value, path) => {
  const raw = record(value, path);
  return {
    base: nullable(text)(raw.base ?? null, `${path}.base`),
    profile: nullable(text)(raw.profile ?? null, `${path}.profile`),
    from: nullable(from)(raw.from ?? null, `${path}.from`),
  };
};

/** A run as it is picked to have another started like it. @param {string} run */
export const likePicked = (run) => `like ${run}`;

/** A pull request as it is picked to have a run begin from it. @param {number} number */
export const pullPicked = (number) => `pull ${number}`;

/** The place that a run began from, as the form holds it. @param {Began['from']} place @returns {Point} */
const copied = (place) => {
  if (place === null) {
    return AT_BASE;
  }
  return place.kind === 'pull'
    ? { ...AT_BASE, kind: 'pull', typed: String(place.number), isCopied: true }
    : { ...AT_BASE, kind: 'run', run: place.run, isCopied: true };
};

/**
 * What the form of a start opens with, by what was picked: the run it is to be like, `null` for none, the
 * base branch and the place.
 * @param {string} pick
 * @param {Pick<import('./kanban-item.js').Item, 'runs'> | null} item
 * @returns {{ run: Run | null, base: string, point: Point }}
 */
export function openedWith(pick, item) {
  const run = item?.runs.find((one) => likePicked(one.run) === pick) ?? null;
  const number = /^pull ([1-9]\d*)$/.exec(pick)?.[1];
  return {
    run,
    base: run?.began?.base ?? '',
    point: number === undefined ? copied(run?.began?.from ?? null) : { ...AT_BASE, kind: 'pull', typed: number },
  };
}

/** Whether a run can work with the agents of a profile on a machine. @param {Machine} machine @param {string | null} profile */
const hasAgents = ({ agents }, profile) => profile === null || agents.some((one) => one.profile === profile && one.why === null);

/** Whether a run can follow a pipeline on a machine. @param {Machine} machine @param {string | null} name */
const hasPipeline = ({ pipelines }, name) => name === null || fitsPipeline(pipelines, name);

/**
 * What is chosen in the form, as `settle` has it; for a run like another that is agents, on its machine, with
 * its profile and its pipeline. What is gone from the machine is left to it. Once a machine is chosen, or the
 * person does the work themselves, the other run says nothing more.
 * @param {Chosen} chosen
 * @param {Offer} offer
 * @param {Run | null} run
 * @returns {Chosen}
 */
export function settleLike(chosen, offer, run) {
  if (run === null || !offer.known || chosen.who === 'me' || chosen.machine !== null) {
    return settle(chosen, offer);
  }
  const its = offer.machines.filter(({ machine, fits }) => fits && machine.id === run.machine?.id);
  const settled = settle({ ...chosen, who: 'agents', machine: its.length === 1 ? its[0]?.machine ?? null : null }, offer);
  const { machine } = settled;
  const profile = run.began?.profile ?? null;
  return {
    ...settled,
    profile: machine === null || hasAgents(machine, profile) ? profile : null,
    pipeline: machine === null || hasPipeline(machine, run.pipeline) ? run.pipeline : null,
  };
}

/**
 * Why the machine of a run is not the one chosen; `null` when nothing keeps it from that.
 * @param {Run} run
 * @param {Offer} offer
 * @param {Machine | null} on
 * @returns {string | null}
 */
function machineGone({ machine }, { machines }, on) {
  if (machine === null) {
    return 'That run did not say on which machine it worked.';
  }
  const its = machines.filter((one) => one.machine.id === machine.id);
  if (its.length === 0) {
    return `That run worked on ${machine.host}, which does not listen now.`;
  }
  const [lame] = its.filter(({ fits }) => !fits);
  if (its.every(({ fits }) => !fits) && lame !== undefined) {
    return `That run worked on ${machine.host}. ${lame.note ?? ''}`;
  }
  return on === null && its.length > 1 ? `${machine.host} listens in more than one checkout. Choose the one to work in.` : null;
}

/**
 * What a run like another cannot have of it, each in words, once it is known what there is.
 * @param {Run} run
 * @param {Offer} offer
 * @param {Machine | null} on the machine chosen
 * @returns {readonly string[]}
 */
export function goneFrom(run, offer, on) {
  if (!offer.known) {
    return [];
  }
  const profile = run.began?.profile ?? null;
  return [
    machineGone(run, offer, on),
    run.began === null ? 'That run did not say which agents it had and where it began. Look at both here.' : null,
    on === null || hasAgents(on, profile) ? null : `On ${on.host} no run can work with the agents of profile ${profile} now.`,
    on === null || hasPipeline(on, run.pipeline) ? null : `On ${on.host} no run can follow the pipeline ${run.pipeline} now.`,
  ].filter((words) => words !== null);
}

/** @typedef {import('./kanban-start-point.js').StartsKnown} StartsKnown */

/**
 * Why no run can begin from each place on a machine that is new enough; `null` when one can, or it is not
 * known yet.
 * @type {Readonly<Record<Point['kind'], (point: Point, known: StartsKnown, on: Machine) => string | null>>}
 */
const PLACE_GONE = Object.freeze({
  base: () => null,
  pull: (point, known) => {
    const pull = pullAt(point, known);
    return pull === null || pull.whyNot === null ? null : `That run began from #${pull.number}, and none can now: ${pull.whyNot}`;
  },
  run: (point, { told }, { host }) => (told === null || told.runs.some(({ run }) => run === point.run)
    ? null
    : `That run began from the work of ${point.run}, which ${host} does not offer now.`),
});

/** @param {Point} point @param {StartsKnown} known @param {Machine} on */
const placeGone = (point, known, on) => (point.kind !== 'base' && !on.beginsFrom
  ? `That run did not begin from the base branch. ${tooOld(on)}`
  : PLACE_GONE[point.kind](point, known, on));

/**
 * The place the form has: one copied from another run gives way to the base when none can begin there now,
 * and `gone` says why. A place the person chose here stays.
 * @param {Point} point
 * @param {StartsKnown} known
 * @param {Machine | null} on
 * @returns {{ point: Point, gone: string | null }}
 */
export function settledPoint(point, known, on) {
  const gone = point.isCopied && on !== null ? placeGone(point, known, on) : null;
  return { point: gone === null ? point : AT_BASE, gone };
}
