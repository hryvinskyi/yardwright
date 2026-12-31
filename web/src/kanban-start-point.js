// @ts-check
/**
 * Where a run that is started on the board begins: from the base branch, from an open pull request, or
 * from the work of another run. What the form offers and asks about for each place, and what it waits for.
 * Pure: the form only draws it.
 */

import { withSignsShown } from './hidden-signs.js';
import { tooOld } from './kanban-control.js';
import { pullNamed, shortNameOf } from './kanban-pull-names.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-starts.js').OfferedPull} OfferedPull */
/** @typedef {import('./kanban-starts.js').OfferedRun} OfferedRun */
/** @typedef {import('./kanban-starts.js').StartsKnown} StartsKnown */

/** @typedef {'base' | 'pull' | 'run'} PointKind */

/**
 * Where the person has the run begin. A pull request is the one picked in the list, or, while something is
 * typed, the one that names. `agreed` is the mark of the pull request that the person gave their word for.
 * `isCopied` is whether the place was taken from another run and not chosen here.
 * @typedef {object} Point
 * @property {PointKind} kind
 * @property {OfferedPull | null} pull
 * @property {string} typed
 * @property {string | null} run
 * @property {string | null} agreed
 * @property {boolean} isCopied
 */

/** @type {Readonly<Point>} */
export const AT_BASE = Object.freeze({ kind: 'base', pull: null, typed: '', run: null, agreed: null, isCopied: false });

/**
 * The place once another machine is chosen. What one machine listed is nothing of another; what was named stays:
 * the pull request that was typed, and the run that another one began from. The word of the person was given for
 * one machine, so it goes in any case.
 * @param {Point} point
 * @returns {Point}
 */
export const onAnother = (point) => ({ ...point, pull: null, run: point.isCopied ? point.run : null, agreed: null });

/** What the word of a person is given for: a pull request as it was shown, at one commit. @param {OfferedPull} pull */
export const markOf = ({ pr, head }) => `${pr} ${head}`;

/**
 * The pull request a run would begin from, as the machine told of it last; `null` while none is chosen or
 * the one typed is not read.
 * @param {Point} point
 * @param {StartsKnown} known
 * @returns {OfferedPull | null}
 */
export function pullAt({ kind, pull, typed }, { list: listed, one }) {
  if (kind !== 'pull') {
    return null;
  }
  if (typed.trim() !== '') {
    return one.standing === 'told' && one.sought === typed.trim() ? one.pulls[0] ?? null : null;
  }
  return pull === null ? null : listed.pulls.find(({ pr }) => pr === pull.pr) ?? pull;
}

/**
 * What is asked of the person before a run begins from a pull request: whether it pushes to the branch of
 * somebody else, or whether the code of a fork may run. Named as the request names their word for it.
 * @param {OfferedPull} pull
 * @returns {'their_branch' | 'fork_code' | null}
 */
export function secondOf({ isFork, isOwn }) {
  if (isFork) {
    return 'fork_code';
  }
  return isOwn ? null : 'their_branch';
}

/**
 * Whether a run goes on in a pull request, or beside it with one of its own.
 * @param {Point} point
 * @param {OfferedPull} pull
 * @returns {'go_on' | 'beside'}
 */
export function wayOf({ agreed }, pull) {
  const second = secondOf(pull);
  return second === null || (second === 'their_branch' && agreed === markOf(pull)) ? 'go_on' : 'beside';
}

/**
 * The pull request a run goes on in, by its full name once the machine told of it. One that is typed counts before
 * that, as it is written: the machine is only asked about it while the form has the person's agents in reach.
 * @param {Point} point
 * @param {StartsKnown} known
 * @returns {import('./kanban-pull-names.js').PullName | null}
 */
export function goesOnIn(point, known) {
  if (point.kind !== 'pull') {
    return null;
  }
  const pull = pullAt(point, known);
  if (pull === null) {
    return pullNamed(point.typed);
  }
  return wayOf(point, pull) === 'go_on' ? pullNamed(pull.pr) : null;
}

/** @type {Readonly<Record<PointKind, string>>} */
const TITLES = Object.freeze({ base: tr('The base branch'), pull: tr('An open pull request'), run: tr('The work of another run') });

/** @type {readonly PointKind[]} */
const KINDS = ['base', 'pull', 'run'];

/**
 * The places to choose from on a machine; one it cannot begin from is out of reach.
 * @param {Pick<Machine, 'beginsFrom'>} on
 * @returns {readonly { kind: PointKind, title: string, out: boolean }[]}
 */
export const pointRows = ({ beginsFrom }) => KINDS.map((kind) => ({ kind, title: TITLES[kind], out: kind !== 'base' && !beginsFrom }));

/** What a person reads who typed something else than a pull request. */
export const NO_PULL_NAMED = tr('Write the number of a pull request, such as 12, or its address on GitHub.');

/** @param {Point} point @param {StartsKnown} known @param {Pick<Machine, 'host'>} on @returns {string | null} */
function pullStops(point, known, { host }) {
  const typed = point.typed.trim();
  if (typed !== '' && pullNamed(typed) === null) {
    return NO_PULL_NAMED;
  }
  const pull = pullAt(point, known);
  if (pull === null) {
    return typed === '' ? tr('Choose a pull request.') : tr('The pull request is not read yet.');
  }
  if (pull.whyNot !== null) {
    return tr('No run can begin from {pull}: {why}', { pull: shortNameOf(pull.pr), why: withSignsShown(pull.whyNot) });
  }
  return secondOf(pull) === 'fork_code' && point.agreed !== markOf(pull)
    ? tr('Agree first that the code of {pull} runs on {host}.', { pull: shortNameOf(pull.pr), host })
    : null;
}

/**
 * Why a run cannot begin there yet, for each place.
 * @type {Readonly<Record<PointKind, (point: Point, known: StartsKnown, on: Pick<Machine, 'host'>) => string | null>>}
 */
const STOPS = Object.freeze({
  base: () => null,
  pull: pullStops,
  run: ({ run }, { told }) => {
    if (told === null) {
      return tr('The runs are not read yet.');
    }
    return told.runs.some((one) => one.run === run) ? null : tr('Choose a run.');
  },
});

/**
 * Why the form cannot be sent with the place chosen; `null` when it can.
 * @param {Point} point
 * @param {StartsKnown} known
 * @param {Pick<Machine, 'host' | 'beginsFrom'>} on
 * @returns {string | null}
 */
export const pointStops = (point, known, on) => (point.kind !== 'base' && !on.beginsFrom ? tooOld(on) : STOPS[point.kind](point, known, on));

/**
 * What can be said of the pull request that a run opens; `null` while it is to open none, or it is not
 * known whether it will. The base is asked for only where the run begins from it: elsewhere the place says it.
 * @param {Point} point
 * @param {StartsKnown} known
 * @returns {{ hasBase: boolean } | null}
 */
export function moreOf(point, known) {
  if (point.kind !== 'pull') {
    return { hasBase: point.kind === 'base' };
  }
  const pull = pullAt(point, known);
  return pull === null || wayOf(point, pull) === 'go_on' ? null : { hasBase: false };
}

/**
 * What a run that begins from the work of another has of it, and what becomes of its own.
 * @param {OfferedRun} run
 * @returns {string}
 */
export const runNote = ({ pull }) => (pull === null
  ? tr('It begins from the last commit of that branch, which stays as it is. Its pull request goes where the one of that run was to go.')
  : `${tr('It begins from what that pull request shows: what that run did not publish is not in it. Its own pull request goes into the branch of that one.')} ${
    tr('Where the project protects branches, a merge there completes the item only when that branch is one of them. Once that branch is deleted, GitHub may have the pull request go elsewhere.')}`);
