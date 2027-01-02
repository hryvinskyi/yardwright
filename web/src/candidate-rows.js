// @ts-check
/**
 * What stands on the page of the candidates of one place: which of them have a row, in which order, and what each
 * row says. A candidate that the project decides on, or that was published, stands on the page as its proposal and
 * has no row here. Pure: what was asked and when is given.
 */

import { tr, trCount } from './translate.js';

/** @typedef {import('./candidate-answers.js').Here} Here */
/** @typedef {import('./candidate-answers.js').Kept} Kept */
/** @typedef {import('./candidate-answers.js').Process} Process */
/** @typedef {import('./candidate-answers.js').ProcessKind} ProcessKind */
/** @typedef {import('./candidate-answers.js').Standing} Standing */
/** @typedef {import('./candidate-report.js').CandidateReport} CandidateReport */

/** Where a proposal stands: it waits for somebody, it was published, or it came to nothing. @typedef {'open' | 'published' | 'closed'} ProposalStands */

/** How a candidate is checked once more; `without` names the changes to leave out by their places. @typedef {'go_on' | 'all_over' | { without: readonly number[] }} How */

/** Changes that are to be checked together: by which scenario, and those that the project lists or these branches, in the order in which they are joined. @typedef {{ scenario: string, changes: 'listed' | { branches: readonly string[] } }} CheckOf */

/** What a person wants done about a candidate, or to have one made. To stop a check its own key is given. @typedef {{ do: 'propose' | 'tell' | 'remove' } | { do: 'publish', proposal: number } | { do: 'again', how: How } | { do: 'stop', key: string } | ({ do: 'check' } & CheckOf)} Want */

/** The same as it is asked of a machine, under its key. @typedef {{ do: 'propose' | 'tell' | 'remove', key: string, candidate: string } | { do: 'publish', key: string, candidate: string, proposal: number } | { do: 'again', key: string, candidate: string, how: How } | { do: 'stop', key: string } | ({ do: 'check', key: string } & CheckOf)} Wanted */

/**
 * Something this page asked of a machine: it is on its way; the machine has begun it; nobody knows whether the
 * machine heard of it; or it was refused, and why.
 * @typedef {object} Ask
 * @property {string} id
 * @property {Wanted} want
 * @property {string | null} of the row it was asked for in; `null` for a check, which has none before it is begun
 * @property {string | null} scenario the one that the candidate is made by
 * @property {'sending' | 'began' | 'silent' | 'refused'} standing
 * @property {string | null} why
 * @property {boolean} isOfNames whether it was refused for the name of a branch
 * @property {boolean} isSettled whether what came of it stands among what the machine tells
 */

/** Something that is said in a row: the page's words, and behind them the machine's own. @typedef {{ lead: string, words: string | null, repeats: string | null, putsAway: string | null }} Note `repeats` is the ask that can be sent again, `putsAway` the key under which it is taken away */

/** @typedef {'plain' | 'busy' | 'bad' | 'warn'} Tone */

/**
 * @typedef {object} Row
 * @property {string} id the candidate, or the key of what has none yet
 * @property {string | null} candidate the one whose report can be read
 * @property {string} title
 * @property {string | null} named the candidate's own name, for a row of a candidate
 * @property {string | null} scenario
 * @property {Date | null} at when it was begun
 * @property {{ words: string, tone: Tone }} state
 * @property {readonly Note[]} notes
 * @property {boolean} isAsked whether the machine is asked for something here and has not begun it
 * @property {Standing | 'unreadable' | 'nameless'} standing `nameless` is what has no candidate yet
 * @property {boolean} isAtWork whether something is at work on it
 * @property {string | null} check the key of the check at work, by which it can be stopped
 * @property {boolean} isProposed whether this page proposed it, and its proposal is not on the page yet
 * @property {boolean} mayBeProposed
 * @property {boolean} hasFreeRecords whether no command of the terminal is at work there
 */

/** Of several proposals of one candidate the last of these counts. @type {readonly ProposalStands[]} */
const COUNTS = ['closed', 'published', 'open'];

/**
 * How the proposals of each candidate stand.
 * @param {readonly { candidate: string, place: ProposalStands }[]} proposals
 * @returns {ReadonlyMap<string, ProposalStands>}
 */
export function proposalsOf(proposals) {
  return new Map(COUNTS.flatMap((stands) => proposals.filter(({ place }) => place === stands).map(({ candidate }) => /** @type {const} */ ([candidate, stands]))));
}

/** What is at work, by its kind. @type {Readonly<Record<Exclude<ProcessKind, 'check' | 'again'>, string>>} */
const WORKS = Object.freeze({
  propose: tr('Being proposed'),
  publish: tr('Being published'),
  tell: tr('Telling its items'),
  remove: tr('Being removed'),
});

/** What did not come of it, by its kind. @type {Readonly<Record<ProcessKind, string>>} */
const NOT_DONE = Object.freeze({
  check: tr('It was not checked:'),
  again: tr('It was not checked:'),
  propose: tr('It was not proposed:'),
  publish: tr('It was not published:'),
  tell: tr('Its items were not told:'),
  remove: tr('It was not removed:'),
});

/** The code of what a person stopped. */
const STOPPED = 'stopped';

/** @param {Process} process */
const isCheck = ({ kind }) => kind === 'check' || kind === 'again';

/** @param {Process | null} process */
const wasStopped = (process) => process?.state.kind === 'refused' && process.state.said.code === STOPPED;

/** @param {string} lead @param {string | null} words @param {Partial<Note>} [can] @returns {Note} */
const note = (lead, words, can = {}) => ({ lead, words, repeats: null, putsAway: null, ...can });

/** What is said of something that ended. @param {Process} process @param {string} notDone @returns {readonly Note[]} */
function endOf({ key, kind, state }, notDone) {
  const putsAway = key;
  if (state.kind === 'refused') {
    return state.said.code === STOPPED ? [] : [note(notDone, state.said.words, { putsAway })];
  }
  if (state.kind === 'unsure') {
    return [state.said === null
      ? note(tr('Nobody knows what came of it: its process is gone.'), null, { putsAway })
      : note(tr('Nobody knows what came of it:'), state.said.words, { putsAway })];
  }
  return state.kind === 'done' && kind === 'tell' ? [note(tr('Its items were told.'), null, { putsAway })] : [];
}

/** What is said of something this page asked for. @param {Ask} ask @param {string} host @returns {readonly Note[]} */
function askNotes({ id, want, standing, why, isSettled }, host) {
  if (isSettled) {
    return [];
  }
  if (standing === 'sending') {
    return [note(tr('Asking {host}…', { host }), null)];
  }
  if (standing === 'silent') {
    const lead = want.do === 'stop' ? tr('It is not known whether {host} ends it.', { host }) : tr('It is not known whether {host} began it.', { host });
    return [note(lead, null, { repeats: id })];
  }
  return standing === 'refused' ? [note(why ?? '', null, { putsAway: want.key })] : [];
}

/** The one that was begun last, of those at hand in the order of the machine. @param {readonly Process[]} processes @returns {Process | null} */
export const lastOf = (processes) => processes.reduce((/** @type {Process | null} */ last, one) => (last !== null && last.beganAt >= one.beganAt ? last : one), null);

/**
 * How a candidate stands, where nothing is at work on it.
 * @type {Readonly<Record<Exclude<Standing, 'checking' | 'broken'>, { words: string, tone: Tone }>>}
 */
const STANDS = Object.freeze({
  open: { words: tr('Not checked to the end'), tone: 'plain' },
  passed: { words: tr('Passed'), tone: 'plain' },
  no_answer: { words: tr('No answer'), tone: 'warn' },
  unsteady: { words: tr('Not steady'), tone: 'warn' },
  base_fails: { words: tr('The base fails'), tone: 'warn' },
});

/** @param {Extract<Kept, { kind: 'read' }>} kept @param {CandidateReport | undefined} report @returns {Row['state']} */
function standsAt({ standing, trials, mostTrials }, report) {
  if (standing === 'checking') {
    return { words: tr('Checking, {trials} of {most} trials', { trials, most: mostTrials }), tone: 'busy' };
  }
  if (standing === 'broken') {
    const count = report?.verdict?.kind === 'broken' ? report.verdict.changes.length : null;
    return { words: count === null ? tr('Its changes break it') : trCount('{count} change breaks it', '{count} changes break it', count), tone: 'bad' };
  }
  return STANDS[standing];
}

/**
 * @typedef {object} Shown what the rows of one place are made from
 * @property {Here} here
 * @property {string} host
 * @property {ReadonlyMap<string, ProposalStands>} proposals
 * @property {readonly Ask[]} asks those of this place
 * @property {(key: string) => boolean} isPutAway whether the person took away what is said of something that ended
 * @property {ReadonlyMap<string, CandidateReport>} reports those that are known, by the candidate
 */

/** @param {Extract<Kept, { kind: 'read' }>} kept @param {Shown} shown @returns {Row} */
function rowOf(kept, { here, host, asks, isPutAway, reports }) {
  const { candidate, name, recipient, beganAt, standing, mayBeProposed } = kept;
  const last = lastOf(here.processes.filter((process) => process.candidate === candidate));
  const runs = last?.state.kind === 'runs' ? last : null;
  const own = asks.filter((ask) => ask.of === candidate);
  const isStopping = own.some(({ want, standing: stands, isSettled }) => want.do === 'stop' && stands === 'began' && !isSettled);
  const isProposed = runs === null && last?.state.kind === 'done' && asks.some(({ want }) => want.do === 'propose' && want.key === last.key);
  const state = () => {
    if (isStopping) {
      return { words: tr('Stopping the check'), tone: /** @type {const} */ ('busy') };
    }
    if (runs !== null) {
      const { kind } = runs;
      return kind === 'check' || kind === 'again'
        ? standsAt({ ...kept, standing: 'checking' }, undefined)
        : { words: WORKS[kind], tone: /** @type {const} */ ('busy') };
    }
    if (standing === 'checking' && here.isBusyInTerminal) {
      return { words: tr('Checking in the terminal'), tone: /** @type {const} */ ('busy') };
    }
    if (isProposed) {
      return { words: tr('Proposed'), tone: /** @type {const} */ ('plain') };
    }
    return standing === 'open' && wasStopped(last) ? { words: tr('Stopped'), tone: /** @type {const} */ ('plain') } : standsAt(kept, reports.get(candidate));
  };
  return {
    id: candidate,
    candidate,
    title: tr('{name} for {recipient}', { name, recipient }),
    named: name,
    scenario: name,
    at: beganAt,
    state: state(),
    notes: [...(last === null || isPutAway(last.key) ? [] : endOf(last, NOT_DONE[last.kind])), ...own.flatMap((ask) => askNotes(ask, host))],
    isAsked: own.some(({ standing: stands, isSettled }) => !isSettled && (stands === 'sending' || stands === 'began')),
    standing,
    isAtWork: runs !== null || standing === 'checking',
    check: runs !== null && isCheck(runs) ? runs.key : null,
    isProposed,
    mayBeProposed,
    hasFreeRecords: !here.isBusyInTerminal,
  };
}

/** @param {Extract<Kept, { kind: 'unreadable' }>} kept @param {Shown} shown @returns {Row} */
function unreadableRow({ candidate, why }, { here, host, asks, isPutAway }) {
  const last = lastOf(here.processes.filter((process) => process.candidate === candidate));
  const own = asks.filter((ask) => ask.of === candidate);
  const isAtWork = last?.state.kind === 'runs';
  return {
    id: candidate,
    candidate: null,
    title: tr('A candidate'),
    named: null,
    scenario: null,
    at: null,
    state: isAtWork && last.kind === 'remove' ? { words: WORKS.remove, tone: 'busy' } : { words: tr('Cannot be read'), tone: 'warn' },
    notes: [
      note(why, null),
      ...(last === null || isPutAway(last.key) ? [] : endOf(last, NOT_DONE[last.kind])),
      ...own.flatMap((ask) => askNotes(ask, host)),
    ],
    isAsked: own.some(({ standing, isSettled }) => !isSettled && (standing === 'sending' || standing === 'began')),
    standing: 'unreadable',
    isAtWork,
    check: null,
    isProposed: false,
    mayBeProposed: false,
    hasFreeRecords: !here.isBusyInTerminal,
  };
}

/** @param {Process} process @param {string | null} scenario @param {Shown} shown @returns {Row} */
function namelessRow(process, scenario, { here, host, asks }) {
  const { key, beganAt, state } = process;
  const own = asks.filter((ask) => ask.of === key);
  const runs = state.kind === 'runs';
  const isStopping = runs && own.some(({ standing, isSettled }) => standing === 'began' && !isSettled);
  const words = () => {
    if (isStopping) {
      return tr('Stopping the check');
    }
    if (runs) {
      return tr('At work');
    }
    if (state.kind === 'unsure') {
      return tr('Not known');
    }
    return wasStopped(process) ? tr('Stopped') : tr('Not begun');
  };
  const ended = scenario === null ? tr('A check') : tr('The check of {name}', { name: scenario });
  const working = scenario === null ? tr('Putting changes together') : tr('Putting the changes of {name} together', { name: scenario });
  return {
    id: key,
    candidate: null,
    title: runs ? working : ended,
    named: null,
    scenario,
    at: beganAt,
    state: { words: words(), tone: runs ? 'busy' : 'plain' },
    notes: [
      ...(wasStopped(process) ? [note(tr('It was stopped before the changes were put together.'), null, { putsAway: key })] : endOf(process, tr('Nothing was checked:'))),
      ...own.flatMap((ask) => askNotes(ask, host)),
    ],
    isAsked: own.some(({ standing, isSettled }) => !isSettled && (standing === 'sending' || standing === 'began')),
    standing: 'nameless',
    isAtWork: runs,
    check: runs ? key : null,
    isProposed: false,
    mayBeProposed: false,
    hasFreeRecords: !here.isBusyInTerminal,
  };
}

/**
 * The checks without a candidate that have a row: those at work, and those that ended so and were neither put away
 * nor followed by one of the same scenario that came to its end.
 * @param {Shown} shown
 * @returns {readonly Row[]}
 */
function namelessRows(shown) {
  const { here: { kept, processes }, asks, isPutAway } = shown;
  const scenarioOf = (/** @type {Process} */ { key, candidate }) => {
    const made = kept.find((one) => one.kind === 'read' && one.candidate === candidate);
    return asks.find(({ want }) => want.do !== 'stop' && want.key === key)?.scenario ?? (made?.kind === 'read' ? made.name : null);
  };
  const isFollowed = (/** @type {Process} */ process) => {
    const scenario = scenarioOf(process);
    return scenario !== null && processes.some((later) => isCheck(later) && later.state.kind === 'done' && later.beganAt > process.beganAt && scenarioOf(later) === scenario);
  };
  return processes
    .filter((process) => isCheck(process) && process.candidate === null && process.state.kind !== 'done')
    .filter((process) => process.state.kind === 'runs' || (!isPutAway(process.key) && !isFollowed(process)))
    .map((process) => namelessRow(process, scenarioOf(process), shown));
}

/**
 * The rows of one place, what has no candidate yet first.
 * @param {Shown} shown
 * @returns {readonly Row[]}
 */
export function rowsOf(shown) {
  const stands = shown.here.kept.filter(({ candidate }) => (shown.proposals.get(candidate) ?? 'closed') === 'closed');
  return [...namelessRows(shown), ...stands.map((kept) => (kept.kind === 'read' ? rowOf(kept, shown) : unreadableRow(kept, shown)))];
}
