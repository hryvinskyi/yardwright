// @ts-check
/**
 * What a machine says that a run can begin from, parsed, and how the question for it stands: the pull
 * requests that were listed, the one that was typed, and why nothing came. Pure: nothing here asks or draws.
 */

import { flag, id, list, nullable, oneOf, oneWay, record, text } from './shape.js';
import { tr } from './translate.js';

/**
 * A pull request a machine tells of, `pr` being its full name and `head` the commit it shows; `whyNot` says why
 * no run can begin from it.
 * @typedef {object} OfferedPull
 * @property {string} pr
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
    pr: text(raw.pr, `${path}.pr`),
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

/** What the machine chosen said; what another one did is nothing of it. @param {{ listener: string } | null} on @param {StartsKnown} known */
export const saidOn = (on, known) => (on !== null && known.listener === on.listener ? known : NOT_ASKED);

/** What the pull request typed into the form is sought for, or the list. @typedef {'list' | 'one'} Of */

/** Why one pull request was not found. @param {string} host @param {string} sought */
const notFound = (host, sought) => tr('{host} found no pull request {sought}.', { host, sought });

/**
 * Why nothing came of a question that the machine did not answer.
 * @type {Readonly<Record<'silent' | 'failed' | 'signed-out' | 'given-up', (host: string) => string | null>>}
 */
const UNANSWERED = Object.freeze({
  silent: (host) => tr('{host} did not answer.', { host }),
  failed: (host) => tr('The server could not be reached, so {host} may not have been asked.', { host }),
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

/**
 * What is said of a list of pull requests that is not the whole of them, or is empty; `null` when nothing is.
 * @param {Look} look
 * @returns {string | null}
 */
export function listNote({ sought, pulls, rest }) {
  if (pulls.length > 0) {
    return {
      nothing: null,
      more: tr('Only the {length} that came first are here. Search for the others.', { length: pulls.length }),
      not_looked_at: tr('Not every open pull request was looked at, so more of them may fit. If yours is not here, type its number.'),
    }[rest];
  }
  if (rest !== 'nothing') {
    return tr('None fits, but not every one was looked at. If you know its number, type it.');
  }
  return sought === '' ? tr('No pull request is open.') : tr('No open pull request fits.');
}
