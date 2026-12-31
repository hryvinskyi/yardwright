// @ts-check
/**
 * What the machine of a run answers its owner (`GET /ui/api/runs/{run}/asks/{ask}`), parsed: what the
 * programs of the run printed, with a part of one of them; the trees in which its work can be looked at;
 * which files of its pull request conflict; or what became of its work that was to be deleted. Pure: nothing
 * here reads or draws.
 */

import { count, flag, id, instant, list, nullable, oneOf, record, text } from './shape.js';

/** What a run was at when it started a program. @typedef {'preparing' | 'opening' | 'implementing' | 'checking' | 'reviewing' | 'publishing'} OutputStage */
/** Which of what a program prints an output holds: all of it, what it answers with, or what it says beside that. @typedef {'all' | 'out' | 'err'} OutputStream */
/**
 * How a program ended. Of a command that had to fail: `expected_failure` when it did, `unexpected_pass`
 * when it passed.
 * @typedef {'passed' | 'failed' | 'expected_failure' | 'unexpected_pass' | 'disturbed' | 'stopped' | 'out_of_time' | 'unknown'} OutputEnd
 */

/**
 * What a program of a run printed, without the text.
 * @typedef {object} Output
 * @property {number} number its number in the run, by the order the programs were started in
 * @property {string} program a check by its name in the project's settings, an agent by its own
 * @property {OutputStage} stage
 * @property {number} round the round of work it belongs to, from 1
 * @property {OutputStream} stream
 * @property {number} size how much was printed so far, in bytes
 * @property {boolean} isKept whether that is still on its machine
 * @property {Date} began
 * @property {Date | null} ended `null` while it works, and when nobody knows
 * @property {OutputEnd | null} end `null` while it works
 */

/**
 * A part of an output, between two places in it that are bytes from its beginning.
 * @typedef {{ number: number, from: number, to: number, text: string }} OutputPart
 */

/**
 * The tree that is opened for the owner beside the run's own: there can be none, with why unless the run
 * has one of its own; none is there, and one can be made, with why the last try came to nothing; it is
 * made or prepared; it is there; or it is removed.
 * @typedef {{ standing: 'none', why: string | null }
 *   | { standing: 'closed', why: string | null }
 *   | { standing: 'opening', path: string }
 *   | { standing: 'open', path: string, at: string, isReady: boolean, holdsChanges: boolean, why: string | null }
 *   | { standing: 'closing', path: string }} OpenedTree
 */

/** Where the work of a run is on its machine. @typedef {{ own: string | null, opened: OpenedTree }} Trees */

/**
 * Whether the pull request of a run conflicts with its base: the machine still reckons that; nothing
 * conflicts; these files do, `whole` when they are all; something does, and git named no files; or it
 * cannot be told, with why.
 * @typedef {{ standing: 'reckoning' | 'none' | 'unnamed' } | { standing: 'in_files', names: readonly string[], whole: boolean }
 *   | { standing: 'unknown', why: string }} Conflicts
 */

/** A commit that a deletion would lose. @typedef {{ commit: string, title: string }} LostCommit */

/**
 * What became of the work of a run that was to be deleted: the machine is at it; it is gone; it holds
 * commits that are nowhere else, `more` of them not named, and goes only once its owner agrees to lose those
 * up to `tip`; or it was kept, with why.
 * @typedef {{ standing: 'deleting' | 'deleted' } | { standing: 'only_here', tip: string, commits: readonly LostCommit[], more: number }
 *   | { standing: 'kept', why: string }} Deletion
 */

/**
 * @typedef {{ kind: 'outputs', outputs: readonly Output[], part: OutputPart | null } | { kind: 'trees', trees: Trees }
 *   | { kind: 'conflicts', conflicts: Conflicts } | { kind: 'deletion', deletion: Deletion }} MachineAnswer
 */

/** @type {readonly OutputStage[]} */
const STAGES = ['preparing', 'opening', 'implementing', 'checking', 'reviewing', 'publishing'];
/** @type {readonly OutputStream[]} */
const STREAMS = ['all', 'out', 'err'];
/** @type {readonly OutputEnd[]} */
const ENDS = ['passed', 'failed', 'expected_failure', 'unexpected_pass', 'disturbed', 'stopped', 'out_of_time', 'unknown'];

/** @type {import('./shape.js').Parse<Output>} */
const output = (value, path) => {
  const raw = record(value, path);
  return {
    number: id(raw.number, `${path}.number`),
    program: text(raw.program, `${path}.program`),
    stage: oneOf(STAGES)(raw.stage, `${path}.stage`),
    round: count(raw.round, `${path}.round`),
    stream: oneOf(STREAMS)(raw.stream, `${path}.stream`),
    size: count(raw.size, `${path}.size`),
    isKept: flag(raw.is_kept, `${path}.is_kept`),
    began: instant(raw.began_at, `${path}.began_at`),
    ended: nullable(instant)(raw.ended_at, `${path}.ended_at`),
    end: nullable(oneOf(ENDS))(raw.end, `${path}.end`),
  };
};

/** @type {import('./shape.js').Parse<OutputPart>} */
const part = (value, path) => {
  const raw = record(value, path);
  return {
    number: id(raw.number, `${path}.number`),
    from: count(raw.from, `${path}.from`),
    to: count(raw.to, `${path}.to`),
    text: text(raw.text, `${path}.text`),
  };
};

/**
 * How each standing of the opened tree is parsed.
 * @type {{ [S in OpenedTree['standing']]: (raw: Record<string, unknown>, path: string) => Extract<OpenedTree, { standing: S }> }}
 */
const OPENED = {
  none: (raw, path) => ({ standing: 'none', why: nullable(text)(raw.why, `${path}.why`) }),
  closed: (raw, path) => ({ standing: 'closed', why: nullable(text)(raw.why, `${path}.why`) }),
  opening: (raw, path) => ({ standing: 'opening', path: text(raw.path, `${path}.path`) }),
  open: (raw, path) => ({
    standing: 'open',
    path: text(raw.path, `${path}.path`),
    at: text(raw.at, `${path}.at`),
    isReady: flag(raw.is_ready, `${path}.is_ready`),
    holdsChanges: flag(raw.holds_changes, `${path}.holds_changes`),
    why: nullable(text)(raw.why, `${path}.why`),
  }),
  closing: (raw, path) => ({ standing: 'closing', path: text(raw.path, `${path}.path`) }),
};

/** @type {readonly OpenedTree['standing'][]} */
const STANDINGS = ['none', 'closed', 'opening', 'open', 'closing'];

/** @type {import('./shape.js').Parse<Trees>} */
const trees = (value, path) => {
  const raw = record(value, path);
  const opened = record(raw.opened, `${path}.opened`);
  return {
    own: nullable(text)(raw.own, `${path}.own`),
    opened: OPENED[oneOf(STANDINGS)(opened.standing, `${path}.opened.standing`)](opened, `${path}.opened`),
  };
};

/**
 * How each standing of the conflicts is parsed.
 * @type {{ [S in Conflicts['standing']]: (raw: Record<string, unknown>, path: string) => Conflicts }}
 */
const CONFLICTS = {
  reckoning: () => ({ standing: 'reckoning' }),
  none: () => ({ standing: 'none' }),
  unnamed: () => ({ standing: 'unnamed' }),
  in_files: (raw, path) => {
    const files = record(raw.files, `${path}.files`);
    return { standing: 'in_files', names: list(text)(files.names, `${path}.files.names`), whole: flag(files.whole, `${path}.files.whole`) };
  },
  unknown: (raw, path) => ({ standing: 'unknown', why: text(raw.why, `${path}.why`) }),
};

/** @type {readonly Conflicts['standing'][]} */
const CONFLICT_STANDINGS = ['reckoning', 'none', 'unnamed', 'in_files', 'unknown'];

/** @type {import('./shape.js').Parse<Conflicts>} */
const conflicts = (value, path) => {
  const raw = record(value, path);
  return CONFLICTS[oneOf(CONFLICT_STANDINGS)(raw.standing, `${path}.standing`)](raw, path);
};

/** @type {import('./shape.js').Parse<LostCommit>} */
const lostCommit = (value, path) => {
  const raw = record(value, path);
  return { commit: text(raw.commit, `${path}.commit`), title: text(raw.title, `${path}.title`) };
};

/**
 * How each standing of a deletion is parsed.
 * @type {{ [S in Deletion['standing']]: (raw: Record<string, unknown>, path: string) => Deletion }}
 */
const DELETIONS = {
  deleting: () => ({ standing: 'deleting' }),
  deleted: () => ({ standing: 'deleted' }),
  only_here: (raw, path) => ({
    standing: 'only_here',
    tip: text(raw.tip, `${path}.tip`),
    commits: list(lostCommit)(raw.commits, `${path}.commits`),
    more: count(raw.more, `${path}.more`),
  }),
  kept: (raw, path) => ({ standing: 'kept', why: text(raw.why, `${path}.why`) }),
};

/** @type {readonly Deletion['standing'][]} */
const DELETION_STANDINGS = ['deleting', 'deleted', 'only_here', 'kept'];

/** @type {import('./shape.js').Parse<Deletion>} */
const deletion = (value, path) => {
  const raw = record(value, path);
  return DELETIONS[oneOf(DELETION_STANDINGS)(raw.standing, `${path}.standing`)](raw, path);
};

/**
 * How each kind of answer is parsed.
 * @type {{ [K in MachineAnswer['kind']]: (raw: Record<string, unknown>, path: string) => MachineAnswer }}
 */
const ANSWERS = {
  outputs: (raw, path) => ({ kind: 'outputs', outputs: list(output)(raw.outputs, `${path}.outputs`), part: nullable(part)(raw.part, `${path}.part`) }),
  trees: (raw, path) => ({ kind: 'trees', trees: trees(raw.trees, `${path}.trees`) }),
  conflicts: (raw, path) => ({ kind: 'conflicts', conflicts: conflicts(raw.conflicts, `${path}.conflicts`) }),
  deletion: (raw, path) => ({ kind: 'deletion', deletion: deletion(raw.deletion, `${path}.deletion`) }),
};

/** The kinds of answers that name themselves; one that names none is of outputs. */
const NAMED = Object.freeze(/** @type {const} */ (['trees', 'conflicts', 'deletion']));

/**
 * What the machine answered; `null` while it did not.
 * @param {unknown} body the parsed JSON
 * @returns {MachineAnswer | null}
 * @throws {import('./shape.js').ContractError} when the answer is not of that shape
 */
export function parseAnswer(body) {
  return nullable((/** @type {unknown} */ value, /** @type {string} */ path) => {
    const raw = record(value, path);
    return ANSWERS[NAMED.find((kind) => raw[kind] !== undefined) ?? 'outputs'](raw, path);
  })(record(body, '$').answer, '$.answer');
}
