// @ts-check
/**
 * Starting a run like an earlier one: what the form of a start opens with when it is opened for a run that is
 * over, for a start that came to nothing or for a pull request, and what of it is gone by now. Pure.
 */

import { withSignsShown } from './hidden-signs.js';
import { tooOld } from './kanban-control.js';
import { fitsPipeline } from './kanban-pipelines.js';
import { pullNamed } from './kanban-pull-names.js';
import { AT_BASE, pullAt } from './kanban-start-point.js';
import { settle } from './kanban-start.js';

/** @typedef {import('./kanban-began.js').Began} Began */
/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-control.js').Order} Order */
/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-item.js').Run} Run */
/** @typedef {import('./kanban-start.js').Chosen} Chosen */
/** @typedef {import('./kanban-start.js').Offer} Offer */
/** @typedef {import('./kanban-start-point.js').Point} Point */
/** @typedef {import('./kanban-starts.js').StartsKnown} StartsKnown */

/** A run as it is picked to have another started like it. @param {string} run */
export const likePicked = (run) => `like ${run}`;

/** A start as it is picked to be asked for once more. @param {number} order */
export const againPicked = (order) => `again ${order}`;

/** A pull request as it is picked to have a run begin from it. @param {string} name its full name */
export const pullPicked = (name) => `pull ${name}`;

/**
 * An earlier start that another is to be like.
 * @typedef {object} Earlier
 * @property {{ host: string, isIt: (machine: Machine) => boolean } | null} where the machine it was for; `null` when
 *   nobody said
 * @property {string | null} profile
 * @property {string | null} pipeline
 * @property {string | null} unsaid what nobody said of it, in words
 */

/**
 * What the form of a start opens with. `earlier` is `null` for a start that is to be like no other, and `note` says
 * what the person has to choose again.
 * @typedef {object} Opened
 * @property {Earlier | null} earlier
 * @property {string | null} note
 * @property {import('./kanban-start-more.js').More} more
 * @property {Point} point
 */

/** @type {Readonly<Opened>} */
const AFRESH = Object.freeze({ earlier: null, note: null, more: Object.freeze({ base: '', branch: '', opens: '' }), point: AT_BASE });

/**
 * Where the pull request of an earlier start is looked for: among those of its item, and on the machines that
 * listen.
 * @typedef {{ pulls: readonly import('./kanban-pulls.js').Pull[], machines: readonly Machine[] }} Around
 */

/**
 * The repository an earlier start was for, by its id in the project's settings; `null` when its machine does not
 * listen, or does so in several.
 * @param {readonly Machine[]} machines
 * @param {Earlier['where']} where
 * @returns {string | null}
 */
function repositoryOf(machines, where) {
  const [only, ...others] = new Set(machines.filter((one) => where?.isIt(one) === true).map(({ repository }) => repository));
  return others.length > 0 ? null : only ?? null;
}

/**
 * The name of the pull request with this number that an earlier start was for: the full one where the item has it,
 * and else the number, which a machine reads in its own repository.
 * @param {number} number
 * @param {Earlier['where']} where
 * @param {Around} around
 * @returns {string}
 */
function nameOf(number, where, { pulls, machines }) {
  const repository = repositoryOf(machines, where);
  const its = pulls.find(({ pr, repositoryId }) => repository !== null && repositoryId === repository && pullNamed(pr.title)?.number === number);
  return its?.pr.title ?? String(number);
}

/**
 * The place that an earlier run was to begin from, as the form holds it. What the person agreed to for it they
 * are asked for again.
 * @param {Began['from']} place
 * @param {Earlier['where']} where
 * @param {Around} around
 * @returns {Point}
 */
const copied = (place, where, around) => {
  if (place === null) {
    return AT_BASE;
  }
  return place.kind === 'pull'
    ? { ...AT_BASE, kind: 'pull', typed: nameOf(place.number, where, around), isCopied: true }
    : { ...AT_BASE, kind: 'run', run: place.run, isCopied: true };
};

/** @param {Run} run @param {Around} around @returns {Opened} */
function likeRun({ machine, began, pipeline }, around) {
  /** @type {Earlier['where']} */
  const where = machine === null ? null : { host: machine.host, isIt: ({ id }) => id === machine.id };
  return {
    ...AFRESH,
    earlier: {
      where,
      profile: began?.profile ?? null,
      pipeline,
      unsaid: began === null ? 'That run did not say which agents it had and where it began. Look at both here.' : null,
    },
    more: { ...AFRESH.more, base: began?.base ?? '' },
    point: copied(began?.from ?? null, where, around),
  };
}

/** @param {Order} order @param {Around} around @returns {Opened} */
function likeOrder({ asked, host, listener }, around) {
  if (asked === null) {
    return { ...AFRESH, note: 'The place the earlier start was to begin from is not known here. Choose it again.' };
  }
  /** @type {Earlier['where']} */
  const where = { host, isIt: (machine) => machine.listener === listener };
  return {
    ...AFRESH,
    earlier: { where, profile: asked.profile, pipeline: asked.pipeline, unsaid: null },
    more: { base: asked.base ?? '', branch: asked.branch ?? '', opens: asked.opens ?? '' },
    point: copied(asked.from, where, around),
  };
}

/**
 * What the form of a start opens with, by what was picked.
 * @param {string} pick
 * @param {{
 *   item: Pick<Item, 'runs'> | null,
 *   card: Pick<import('./kanban-cards.js').Card, 'pulls'> | null,
 *   control: Pick<import('./kanban-control.js').Control, 'machines' | 'orders'>,
 * }} known
 * @returns {Opened}
 */
export function openedWith(pick, { item, card, control: { machines, orders } }) {
  const around = { pulls: card?.pulls ?? [], machines };
  const run = item?.runs.find((one) => likePicked(one.run) === pick);
  if (run !== undefined) {
    return likeRun(run, around);
  }
  const order = orders.find((one) => againPicked(one.id) === pick);
  if (order !== undefined) {
    return likeOrder(order, around);
  }
  const typed = /^pull (.+)$/.exec(pick)?.[1];
  return typed === undefined ? AFRESH : { ...AFRESH, point: { ...AT_BASE, kind: 'pull', typed } };
}

/** Whether a run can work with the agents of a profile on a machine. @param {Machine} machine @param {string | null} profile */
const hasAgents = ({ agents }, profile) => profile === null || agents.some((one) => one.profile === profile && one.why === null);

/** Whether a run can follow a pipeline on a machine. @param {Machine} machine @param {string | null} name */
const hasPipeline = ({ pipelines }, name) => name === null || fitsPipeline(pipelines, name);

/**
 * What is chosen in the form, as `settle` has it; for a start like an earlier one that is agents, on its machine,
 * with its profile and its pipeline. What is gone from the machine is left to it. Once a machine is chosen, or the
 * person does the work themselves, the earlier one says nothing more.
 * @param {Chosen} chosen
 * @param {Offer} offer
 * @param {Earlier | null} earlier
 * @returns {Chosen}
 */
export function settleLike(chosen, offer, earlier) {
  if (earlier === null || !offer.known || chosen.who === 'me' || chosen.machine !== null) {
    return settle(chosen, offer);
  }
  const its = offer.machines.filter(({ machine, fits }) => fits && earlier.where?.isIt(machine) === true);
  const settled = settle({ ...chosen, who: 'agents', machine: its.length === 1 ? its[0]?.machine ?? null : null }, offer);
  const { machine } = settled;
  const { profile, pipeline } = earlier;
  return {
    ...settled,
    profile: machine === null || hasAgents(machine, profile) ? profile : null,
    pipeline: machine === null || hasPipeline(machine, pipeline) ? pipeline : null,
  };
}

/**
 * Why the machine of an earlier start is not the one chosen; `null` when nothing keeps it from that.
 * @param {Earlier} earlier
 * @param {Offer} offer
 * @param {Machine | null} on
 * @returns {string | null}
 */
function machineGone({ where }, { machines }, on) {
  if (where === null) {
    return 'That run did not say on which machine it worked.';
  }
  const its = machines.filter((one) => where.isIt(one.machine));
  if (its.length === 0) {
    return `The earlier one was for a checkout on ${where.host} that does not listen now.`;
  }
  const [lame] = its.filter(({ fits }) => !fits);
  if (its.every(({ fits }) => !fits) && lame !== undefined) {
    return `The earlier one was for ${where.host}. ${lame.note ?? ''}`;
  }
  return on === null && its.length > 1 ? `${where.host} listens in more than one checkout. Choose the one to work in.` : null;
}

/**
 * What a start like an earlier one cannot have of it, each in words, once it is known what there is.
 * @param {Earlier | null} earlier
 * @param {Offer} offer
 * @param {Machine | null} on the machine chosen
 * @returns {readonly string[]}
 */
export function goneFrom(earlier, offer, on) {
  if (earlier === null || !offer.known) {
    return [];
  }
  const { profile, pipeline, unsaid } = earlier;
  return [
    machineGone(earlier, offer, on),
    unsaid,
    on === null || hasAgents(on, profile) ? null : `On ${on.host} no run can work with the agents of profile ${profile} now.`,
    on === null || hasPipeline(on, pipeline) ? null : `On ${on.host} no run can follow the pipeline ${pipeline} now.`,
  ].filter((words) => words !== null);
}

/**
 * Why no run can begin from each place on a machine that is new enough; `null` when one can, or it is not
 * known yet.
 * @type {Readonly<Record<Point['kind'], (point: Point, known: StartsKnown, on: Machine) => string | null>>}
 */
const PLACE_GONE = Object.freeze({
  base: () => null,
  pull: (point, known) => {
    const pull = pullAt(point, known);
    return pull === null || pull.whyNot === null ? null : `The earlier one was to begin from #${pull.number}, and none can now: ${withSignsShown(pull.whyNot)}`;
  },
  run: (point, { told }, { host }) => {
    if (told === null || told.runs.some(({ run }) => run === point.run)) {
      return null;
    }
    return `The earlier one was to begin from the work of ${point.run}, which ${told.allRuns
      ? `${host} does not offer now.`
      : `is not among the runs ${host} named. Only its latest are named.`}`;
  },
});

/** @param {Point} point @param {StartsKnown} known @param {Machine} on */
const placeGone = (point, known, on) => (point.kind !== 'base' && !on.beginsFrom
  ? `The earlier one was not to begin from the base branch. ${tooOld(on)}`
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
