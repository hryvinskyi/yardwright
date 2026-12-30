// @ts-check
/**
 * Where a run that is started on the board begins: from the base branch, from an open pull request, or
 * from the work of another run. What a machine says there is to begin from, parsed; what of it the form
 * offers and asks about, what it waits for, and what it sends. Pure: the form only draws it.
 */

import { LISTEN } from './kanban-control.js';
import { flag, id, list, nullable, oneOf, oneWay, record, text } from './shape.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-filled.js').Filled} Filled */

/**
 * A pull request a machine tells of, `head` being the commit it shows; `whyNot` says why no run can begin
 * from it.
 * @typedef {object} OfferedPull
 * @property {number} number
 * @property {string} title
 * @property {string | null} author
 * @property {string} branch
 * @property {string} base
 * @property {string} head
 * @property {boolean} isOwn whether the person opened it
 * @property {boolean} isDraft
 * @property {boolean} isFork
 * @property {string | null} whyNot
 */

/** A run whose work another can begin from. @typedef {{ run: string, item: number, branch: string, pull: string | null }} OfferedRun */

/**
 * What of the pull requests a machine does not tell: nothing; more of them; or those it did not look at while
 * it searched.
 * @typedef {'nothing' | 'more' | 'not_looked_at'} Rest
 */

/**
 * What a run can begin from on a machine. `why` says why the pull requests could not be read, and none is
 * told then.
 * @typedef {object} Starts
 * @property {{ pulls: readonly OfferedPull[], rest: Rest, why: string | null }} pulls
 * @property {readonly string[]} branches those a pull request can go into
 * @property {boolean} allBranches
 * @property {readonly OfferedRun[]} runs
 * @property {boolean} allRuns
 */

/** @type {readonly Rest[]} */
const RESTS = ['nothing', 'more', 'not_looked_at'];

/** @type {import('./shape.js').Parse<OfferedPull>} */
const offeredPull = (value, path) => {
  const raw = record(value, path);
  return {
    number: id(raw.number, `${path}.number`),
    title: text(raw.title, `${path}.title`),
    author: nullable(text)(raw.author, `${path}.author`),
    branch: text(raw.branch, `${path}.branch`),
    base: text(raw.base, `${path}.base`),
    head: text(raw.head, `${path}.head`),
    isOwn: flag(raw.is_own, `${path}.is_own`),
    isDraft: flag(raw.is_draft, `${path}.is_draft`),
    isFork: flag(raw.is_fork, `${path}.is_fork`),
    whyNot: nullable(text)(raw.why_not ?? null, `${path}.why_not`),
  };
};

/** @type {import('./shape.js').Parse<Starts['pulls']>} */
const offeredPulls = oneWay(/** @type {Readonly<Record<string, import('./shape.js').Parse<Starts['pulls']>>>} */ ({
  listed: (value, path) => {
    const raw = record(value, path);
    return { pulls: list(offeredPull)(raw.pulls, `${path}.pulls`), rest: oneOf(RESTS)(raw.rest, `${path}.rest`), why: null };
  },
  unread: (value, path) => ({ pulls: [], rest: 'nothing', why: text(record(value, path).why, `${path}.why`) }),
}));

/** @type {import('./shape.js').Parse<OfferedRun>} */
const offeredRun = (value, path) => {
  const raw = record(value, path);
  return {
    run: text(raw.run, `${path}.run`),
    item: id(raw.item, `${path}.item`),
    branch: text(raw.branch, `${path}.branch`),
    pull: nullable(text)(raw.pull ?? null, `${path}.pull`),
  };
};

/** @type {import('./shape.js').Parse<Starts>} */
const starts = (value, path) => {
  const at = `${path}.starts`;
  const raw = record(record(value, path).starts, at);
  return {
    pulls: offeredPulls(raw.pulls, `${at}.pulls`),
    branches: list(text)(raw.branches, `${at}.branches`),
    allBranches: flag(raw.all_branches, `${at}.all_branches`),
    runs: list(offeredRun)(raw.runs, `${at}.runs`),
    allRuns: flag(raw.all_runs, `${at}.all_runs`),
  };
};

/**
 * What a machine says a run can begin from; `null` while it did not answer.
 * @param {unknown} body the parsed JSON
 * @returns {Starts | null}
 * @throws {import('./shape.js').ContractError} when the answer is not of that shape
 */
export const parseStarts = (body) => nullable(starts)(record(body, '$').answer, '$.answer');

/**
 * How a question for pull requests stands: which were sought, `''` for all that are open, and what came of
 * it. `why` says why nothing did.
 * @typedef {object} Look
 * @property {string} sought
 * @property {'unasked' | 'asking' | 'told' | 'failed'} standing
 * @property {string | null} why
 * @property {readonly OfferedPull[]} pulls
 * @property {Rest} rest
 */

/**
 * What the page knows of what a run can begin from on one machine: the pull requests listed, the one that
 * was typed, and the last answer whole.
 * @typedef {{ listener: string | null, told: Starts | null, list: Look, one: Look }} StartsKnown
 */

/** @type {Readonly<Look>} */
const UNASKED = Object.freeze({ sought: '', standing: 'unasked', why: null, pulls: [], rest: 'nothing' });

/** @type {Readonly<StartsKnown>} */
export const NOT_ASKED = Object.freeze({ listener: null, told: null, list: UNASKED, one: UNASKED });

/** What the pull request typed into the form is sought for, or the list. @typedef {'list' | 'one'} Of */

/** Why one pull request was not found. @param {string} host @param {string} sought */
const notFound = (host, sought) => `${host} found no pull request ${sought}.`;

/**
 * Why nothing came of a question that the machine did not answer.
 * @type {Readonly<Record<'silent' | 'failed' | 'signed-out' | 'given-up', (host: string) => string | null>>}
 */
const UNANSWERED = Object.freeze({
  silent: (host) => `${host} did not answer.`,
  failed: (host) => `The server could not be reached, so ${host} may not have been asked.`,
  'signed-out': () => null,
  'given-up': () => null,
});

/**
 * What a question for pull requests came to, and what else the machine told with its answer.
 * @param {import('./machine-ask.js').Heard<Starts>} heard
 * @param {{ of: Of, sought: string, host: string }} asked
 * @returns {{ look: Look, told: Starts | null }}
 */
export function lookAfter(heard, { of, sought, host }) {
  /** @param {string | null} why @returns {Look} */
  const failed = (why) => ({ ...UNASKED, sought, standing: 'failed', why });
  if (heard.kind !== 'answered') {
    return { look: failed(heard.kind === 'refused' ? heard.message : UNANSWERED[heard.kind](host)), told: null };
  }
  const { answer: told } = heard;
  const { pulls, rest, why } = told.pulls;
  if (why !== null) {
    return { look: failed(why), told };
  }
  return of === 'one' && pulls.length !== 1
    ? { look: failed(notFound(host, sought)), told }
    : { look: { sought, standing: 'told', why: null, pulls, rest }, told };
}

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
 * The place once another machine is chosen: what one machine listed is nothing of another, and neither is
 * the word given for it.
 * @param {Point} point
 * @returns {Point}
 */
export const onAnother = (point) => (point.isCopied ? point : { ...point, pull: null, run: null, agreed: null });

/** What the word of a person is given for: a pull request as it was shown, at one commit. @param {OfferedPull} pull */
export const markOf = ({ number, head }) => `${number} ${head}`;

/** What a machine takes for the name of a pull request; it seeks anything else as words. */
const NAMES_PULL = /^(?:(?:#|[\w.-]+\/[\w.-]+#)?[1-9]\d*|(?:https:\/\/)?github\.com\/[\w.-]+\/[\w.-]+\/pull\/[1-9]\d*(?:[/?#].*)?)$/;

/** Whether what is typed names one pull request. @param {string} typed */
export const namesPull = (typed) => NAMES_PULL.test(typed.trim());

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
  return pull === null ? null : listed.pulls.find(({ number }) => number === pull.number) ?? pull;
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
 * The pull request a run goes on in, by its number. One that is typed as a number counts before it is read:
 * the machine is only asked about it while the form has the person's agents in reach.
 * @param {Point} point
 * @param {StartsKnown} known
 * @returns {number | null}
 */
export function goesOnIn(point, known) {
  const pull = pullAt(point, known);
  if (pull !== null) {
    return wayOf(point, pull) === 'go_on' ? pull.number : null;
  }
  const typed = /^#?([1-9]\d*)$/.exec(point.typed.trim())?.[1];
  return point.kind !== 'pull' || typed === undefined ? null : Number(typed);
}

/** What is said of a machine that cannot do what is asked for. @param {Pick<Machine, 'host'>} machine */
export const tooOld = ({ host }) => `The yw on ${host} is too old for this. Update it there and start ${LISTEN} again.`;

/** @type {Readonly<Record<PointKind, string>>} */
const TITLES = Object.freeze({ base: 'The base branch', pull: 'An open pull request', run: 'The work of another run' });

/** @type {readonly PointKind[]} */
const KINDS = ['base', 'pull', 'run'];

/**
 * The places to choose from on a machine; one it cannot begin from is out of reach.
 * @param {Pick<Machine, 'beginsFrom'>} on
 * @returns {readonly { kind: PointKind, title: string, out: boolean }[]}
 */
export const pointRows = ({ beginsFrom }) => KINDS.map((kind) => ({ kind, title: TITLES[kind], out: kind !== 'base' && !beginsFrom }));

/** What a person reads who typed something else than a pull request. */
export const NO_PULL_NAMED = 'Write the number of a pull request, such as 12, or its address on GitHub.';

/** @param {Point} point @param {StartsKnown} known @param {Pick<Machine, 'host'>} on @returns {string | null} */
function pullStops(point, known, { host }) {
  const typed = point.typed.trim();
  if (typed !== '' && !namesPull(typed)) {
    return NO_PULL_NAMED;
  }
  const pull = pullAt(point, known);
  if (pull === null) {
    return typed === '' ? 'Choose a pull request.' : 'The pull request is not read yet.';
  }
  if (pull.whyNot !== null) {
    return `No run can begin from #${pull.number}: ${pull.whyNot}`;
  }
  return secondOf(pull) === 'fork_code' && point.agreed !== markOf(pull)
    ? `Agree first that the code of #${pull.number} runs on ${host}.`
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
      return 'The runs are not read yet.';
    }
    return told.runs.some((one) => one.run === run) ? null : 'Choose a run.';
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
 * What is said of a list of pull requests that is not the whole of them, or is empty; `null` when nothing is.
 * @param {Look} look
 * @returns {string | null}
 */
export function listNote({ sought, pulls, rest }) {
  if (pulls.length > 0) {
    return {
      nothing: null,
      more: `Only the ${pulls.length} that came first are here. Search for the others.`,
      not_looked_at: 'Not every open pull request was looked at, so more of them may fit. If yours is not here, type its number.',
    }[rest];
  }
  if (rest !== 'nothing') {
    return 'None fits, but not every one was looked at. If you know its number, type it.';
  }
  return sought === '' ? 'No pull request is open.' : 'No open pull request fits.';
}

/**
 * What a run that begins from the work of another has of it, and what becomes of its own.
 * @param {OfferedRun} run
 * @returns {string}
 */
export const runNote = ({ pull }) => (pull === null
  ? 'It begins from the last commit of that branch, which stays as it is. Its pull request goes where the one of that run was to go.'
  : 'It begins from what that pull request shows: what that run did not publish is not in it. Its own pull request goes into the branch of that one. '
    + 'A merge there does not complete the item, unless that branch is protected. Once that branch is deleted, GitHub may have the pull request go elsewhere.');

/** The fields of a form that say where a run begins, by their names. */
const FIELDS = Object.freeze({ pull: 'from_pull', head: 'from_head', way: 'from_way', run: 'from_run' });

/**
 * What a form holds of each place.
 * @type {Readonly<Record<PointKind, (point: Point, known: StartsKnown) => import('./kanban-filled.js').Entries>>}
 */
const HOLDS = Object.freeze({
  base: () => [],
  pull: (point, known) => {
    const pull = pullAt(point, known);
    if (pull === null) {
      return [];
    }
    const second = secondOf(pull);
    return [
      [FIELDS.pull, String(pull.number)],
      [FIELDS.head, pull.head],
      [FIELDS.way, wayOf(point, pull)],
      ...(second !== null && point.agreed === markOf(pull) ? [/** @type {const} */ ([second, 'yes'])] : []),
    ];
  },
  run: ({ run }) => (run === null ? [] : [[FIELDS.run, run]]),
});

/**
 * What a form holds of the place chosen, as names and values.
 * @param {Point} point
 * @param {StartsKnown} known
 * @returns {import('./kanban-filled.js').Entries}
 */
export const pointEntries = (point, known) => HOLDS[point.kind](point, known);

/** Where the run is to begin, as a request says it; nothing for the base. @param {Filled} filled @returns {Record<string, unknown>} */
function fromSent(filled) {
  if (filled.text(FIELDS.run) !== '') {
    return { from: { run: filled.text(FIELDS.run) } };
  }
  return filled.text(FIELDS.pull) === '' ? {} : {
    from: {
      pull: {
        number: Number(filled.text(FIELDS.pull)),
        head: filled.text(FIELDS.head),
        way: filled.text(FIELDS.way),
        agreed: { their_branch: filled.text('their_branch') !== '', fork_code: filled.text('fork_code') !== '' },
      },
    },
  };
}

/**
 * Where a run begins and what is said of its pull request, as a request holds them: only what was chosen.
 * @param {Filled} filled
 * @returns {Record<string, unknown>}
 */
export const startSent = (filled) => ({
  ...fromSent(filled),
  ...Object.fromEntries(['base', 'branch', 'opens'].flatMap((name) => (filled.text(name) === '' ? [] : [[name, filled.text(name)]]))),
});
