// @ts-check
/**
 * What the agents of a run did, as the server answers it (`GET /ui/api/runs/{run}/steps`), parsed: a
 * page of steps, the helpers of the run, and whether anything is missing or may still come.
 */

import { RUN_STATES } from './kanban-runs.js';
import { placeTold } from './kanban-turns.js';
import { askedFor } from './kanban-wishes.js';
import { count, flag, id, instant, list, nullable, oneOf, record, text } from './shape.js';

/**
 * A text of a step: its beginning, and when it is long how many bytes were left out and its end.
 * @typedef {{ start: string, leftOut: number, end: string }} StepText
 */

/**
 * A picture that the viewer showed the agent with their words.
 * @typedef {object} WordPicture
 * @property {string} key what names it in its run
 * @property {string} name
 * @property {number} size in bytes
 */

/** @typedef {'read' | 'search' | 'edit' | 'run' | 'web' | 'other'} ToolKind */
/** @typedef {'added' | 'changed' | 'deleted'} FileChange */
/** @typedef {'waiting' | 'doing' | 'done'} PlanState */
/** @typedef {'done' | 'failed' | 'stopped'} HelperEnd */

/**
 * Why a call was refused: its person can allow such a call before a run begins, no setting allows it, or
 * the agent's program does not tell what refused it.
 * @typedef {'can_allow' | 'never' | 'unknown'} Refusal
 */

/** What a reviewer decided: the work may be published, or it goes back. @typedef {'approve' | 'revise'} ReviewDecision */

/** What a reviewer found at a line of a file. @typedef {{ path: string, line: number, text: StepText }} Finding */

/**
 * What a reviewer decided and found.
 * @typedef {object} Review
 * @property {ReviewDecision} decision
 * @property {readonly Finding[]} findings
 * @property {number} leftOut how many more findings there were than are kept
 * @property {{ unshown: boolean } | null} onRequest for one that its person asked for, whether the reviewer
 *   also saw work that the pull request does not show; `null` for one that the run does by itself
 */

/**
 * Why a review that was asked for decided nothing: a person stopped it, it reached a limit, the reviewer
 * changed the work, or it could not be done.
 * @typedef {'stopped' | 'limit' | 'work_changed' | 'failed'} WhyNotReviewed
 */

/**
 * What became of the files as a run went back: they became what they were there, they were that already, or
 * they stayed as they were.
 * @typedef {'brought' | 'same' | 'kept'} FilesThen
 */

/**
 * What happened in a step. A run went back `to` a place, `null` for one not known here; `reply` is how the
 * answer begins that it went to.
 * @typedef {{ kind: 'entered', state: import('./kanban-runs.js').RunState, round: number, program: string | null }
 *   | { kind: 'said', text: StepText, review: Review | null }
 *   | { kind: 'not_reviewed', why: WhyNotReviewed }
 *   | { kind: 'thought', text: StepText | null, tookMs: number | null }
 *   | { kind: 'planned', entries: readonly { text: string, state: PlanState }[] }
 *   | { kind: 'called', call: string, tool: string, does: ToolKind, title: string, input: StepText | null }
 *   | { kind: 'answered', call: string, failed: boolean, exit: number | null, refused: Refusal | null, output: StepText }
 *   | { kind: 'edited', call: string | null, path: string, change: FileChange, diff: StepText | null }
 *   | { kind: 'helper_started', helper: string, role: string, title: string, task: StepText }
 *   | { kind: 'helper_ended', helper: string, state: HelperEnd, summary: StepText | null }
 *   | { kind: 'checked', name: string, passed: boolean, hadToFail: boolean, output: StepText, whole: number | null }
 *   | { kind: 'asked', text: StepText }
 *   | { kind: 'told', text: StepText, pictures: readonly WordPicture[] } & import('./kanban-wishes.js').AskedFor
 *   | { kind: 'went_back', number: number, to: import('./kanban-turns.js').Place | null, files: FilesThen, reply: StepText | null }
 *   | { kind: 'cut_off' }
 *   | { kind: 'lost' }} StepBody
 */

/**
 * A step of a run.
 * @typedef {object} Step
 * @property {number} seq its number in the run
 * @property {Date} at when its machine wrote it down
 * @property {number | null} turn the turn of the run that ended with it
 * @property {StepBody} body
 */

/**
 * A helper the agent of a run started.
 * @typedef {object} Helper
 * @property {string} helper as its steps name it
 * @property {string} role what kind of helper it is
 * @property {string} title its task in short
 * @property {HelperEnd | null} end how it ended; `null` when nothing said so
 * @property {boolean} left whether its agent went on in another session before that was told
 */

/**
 * What the viewer said to the agent, or to a reviewer, and the run has not written down yet.
 * @typedef {object} WaitingWords
 * @property {string} key what a change of them or taking them back names them by
 * @property {string} text
 * @property {Date} saidAt
 * @property {boolean} taken whether the run is given them now, when they can no longer be changed
 * @property {readonly WordPicture[]} pictures those that go with them
 * @property {import('./kanban-wishes.js').Wish} wish what the viewer asks of the agent together with them
 * @property {import('./kanban-wishes.js').ReviewWish | null} forReviewer the review they ask for, when they
 *   go to a reviewer
 * @property {import('./kanban-turns.js').GoingBack | null} back where the run goes back to before the agent
 *   hears them, when they ask for that
 * @property {boolean} picturesNotTaken whether a yw came for them that does not take all that goes with them,
 *   their pictures or their wish, and so was not given them
 */

/**
 * A page of steps, with the run as it stands.
 * @typedef {object} StepPage
 * @property {readonly Step[]} steps by their numbers
 * @property {boolean} more whether there are others past this page, on the side it was asked for
 * @property {readonly Helper[]} helpers of the run or of the session asked for, the one started
 *   first first
 * @property {boolean} ended whether the run is over
 * @property {boolean} full whether the run did more than is kept of one
 * @property {boolean} removed whether it had steps that are no longer kept
 * @property {WaitingWords | null} words
 * @property {number | null} changed how many times the run told what it changed, when any of that is kept
 */

/** @type {import('./shape.js').Parse<StepText>} */
const stepText = (value, path) => {
  const raw = record(value, path);
  return {
    start: text(raw.start, `${path}.start`),
    leftOut: nullable(count)(raw.left_out, `${path}.left_out`) ?? 0,
    end: nullable(text)(raw.end, `${path}.end`) ?? '',
  };
};

/** @type {import('./shape.js').Parse<WordPicture>} */
const wordPicture = (value, path) => {
  const raw = record(value, path);
  return {
    key: text(raw.key, `${path}.key`),
    name: text(raw.name, `${path}.name`),
    size: count(raw.size, `${path}.size`),
  };
};

/** Those of words; the server leaves the field out where there are none. @type {import('./shape.js').Parse<readonly WordPicture[]>} */
const wordPictures = (value, path) => nullable(list(wordPicture))(value, path) ?? [];

/** @type {import('./shape.js').Parse<number>} */
const wholeNumber = (value, path) => (typeof value === 'number' && value < 0 ? -count(-value, path) : count(value, path));

/** @type {readonly ToolKind[]} */
const TOOLS = ['read', 'search', 'edit', 'run', 'web', 'other'];
/** @type {readonly FileChange[]} */
const CHANGES = ['added', 'changed', 'deleted'];
/** @type {readonly PlanState[]} */
const PLAN_STATES = ['waiting', 'doing', 'done'];
/** @type {readonly HelperEnd[]} */
const HELPER_ENDS = ['done', 'failed', 'stopped'];
/** @type {readonly Refusal[]} */
const REFUSALS = ['can_allow', 'never', 'unknown'];
/** @type {readonly ReviewDecision[]} */
const DECISIONS = ['approve', 'revise'];
/** @type {readonly WhyNotReviewed[]} */
const WHYS_NOT_REVIEWED = ['stopped', 'limit', 'work_changed', 'failed'];
/** @type {readonly FilesThen[]} */
const FILES_THEN = ['brought', 'same', 'kept'];

/** @type {import('./shape.js').Parse<Finding>} */
const finding = (value, path) => {
  const raw = record(value, path);
  return { path: text(raw.path, `${path}.path`), line: id(raw.line, `${path}.line`), text: stepText(raw.text, `${path}.text`) };
};

/** @type {import('./shape.js').Parse<Review>} */
const review = (value, path) => {
  const raw = record(value, path);
  return {
    decision: oneOf(DECISIONS)(raw.decision, `${path}.decision`),
    findings: list(finding)(raw.findings, `${path}.findings`),
    leftOut: nullable(count)(raw.left_out, `${path}.left_out`) ?? 0,
    onRequest: nullable((asked, at) => ({ unshown: record(asked, at).unshown === true }))(raw.on_request, `${path}.on_request`),
  };
};

/**
 * How each kind of step is parsed.
 * @type {{ [K in StepBody['kind']]: (raw: Record<string, unknown>, path: string) => Extract<StepBody, { kind: K }> }}
 */
const BODIES = {
  entered: (raw, path) => ({
    kind: 'entered',
    state: oneOf(RUN_STATES)(raw.state, `${path}.state`),
    round: count(raw.round, `${path}.round`),
    program: nullable(text)(raw.program, `${path}.program`),
  }),
  said: (raw, path) => ({
    kind: 'said',
    text: stepText(raw.text, `${path}.text`),
    review: nullable(review)(raw.review, `${path}.review`),
  }),
  // A reason that is not known here comes from a newer yw.
  not_reviewed: (raw, path) => {
    const said = text(raw.why, `${path}.why`);
    return { kind: 'not_reviewed', why: WHYS_NOT_REVIEWED.find((known) => known === said) ?? 'failed' };
  },
  thought: (raw, path) => ({
    kind: 'thought',
    text: nullable(stepText)(raw.text, `${path}.text`),
    tookMs: nullable(count)(raw.took_ms, `${path}.took_ms`),
  }),
  planned: (raw, path) => ({
    kind: 'planned',
    entries: list((value, at) => {
      const entry = record(value, at);
      return { text: text(entry.text, `${at}.text`), state: oneOf(PLAN_STATES)(entry.state, `${at}.state`) };
    })(raw.entries, `${path}.entries`),
  }),
  called: (raw, path) => ({
    kind: 'called',
    call: text(raw.call, `${path}.call`),
    tool: text(raw.tool, `${path}.tool`),
    does: oneOf(TOOLS)(raw.does, `${path}.does`),
    title: text(raw.title, `${path}.title`),
    input: nullable(stepText)(raw.input, `${path}.input`),
  }),
  answered: (raw, path) => ({
    kind: 'answered',
    call: text(raw.call, `${path}.call`),
    failed: flag(raw.failed, `${path}.failed`),
    exit: nullable(wholeNumber)(raw.exit, `${path}.exit`),
    refused: nullable(oneOf(REFUSALS))(raw.refused, `${path}.refused`),
    output: stepText(raw.output, `${path}.output`),
  }),
  edited: (raw, path) => ({
    kind: 'edited',
    call: nullable(text)(raw.call, `${path}.call`),
    path: text(raw.path, `${path}.path`),
    change: oneOf(CHANGES)(raw.change, `${path}.change`),
    diff: nullable(stepText)(raw.diff, `${path}.diff`),
  }),
  helper_started: (raw, path) => ({
    kind: 'helper_started',
    helper: text(raw.helper, `${path}.helper`),
    role: text(raw.role, `${path}.role`),
    title: text(raw.title, `${path}.title`),
    task: stepText(raw.task, `${path}.task`),
  }),
  helper_ended: (raw, path) => ({
    kind: 'helper_ended',
    helper: text(raw.helper, `${path}.helper`),
    state: oneOf(HELPER_ENDS)(raw.state, `${path}.state`),
    summary: nullable(stepText)(raw.summary, `${path}.summary`),
  }),
  checked: (raw, path) => ({
    kind: 'checked',
    name: text(raw.name, `${path}.name`),
    passed: flag(raw.passed, `${path}.passed`),
    hadToFail: raw.had_to_fail === undefined ? false : flag(raw.had_to_fail, `${path}.had_to_fail`),
    output: stepText(raw.output, `${path}.output`),
    whole: raw.whole === undefined ? null : id(raw.whole, `${path}.whole`),
  }),
  asked: (raw, path) => ({ kind: 'asked', text: stepText(raw.text, `${path}.text`) }),
  told: (raw, path) => ({
    kind: 'told',
    text: stepText(raw.text, `${path}.text`),
    pictures: wordPictures(raw.pictures, `${path}.pictures`),
    ...askedFor(raw.wish, `${path}.wish`),
  }),
  // What became of the files is said only in words known here: that they are back is not said on a guess.
  went_back: (raw, path) => {
    const files = text(raw.files, `${path}.files`);
    return {
      kind: 'went_back',
      number: id(raw.return, `${path}.return`),
      to: placeTold(raw.to, `${path}.to`),
      files: FILES_THEN.find((known) => known === files) ?? 'kept',
      reply: nullable(stepText)(raw.reply, `${path}.reply`),
    };
  },
  cut_off: () => ({ kind: 'cut_off' }),
  lost: () => ({ kind: 'lost' }),
};

/** @type {readonly StepBody['kind'][]} */
const KINDS = [
  'entered', 'said', 'thought', 'planned', 'called', 'answered', 'edited', 'helper_started', 'helper_ended', 'checked',
  'asked', 'told', 'not_reviewed', 'went_back', 'cut_off', 'lost',
];

/** @type {import('./shape.js').Parse<Step>} */
const step = (value, path) => {
  const raw = record(value, path);
  return {
    seq: id(raw.seq, `${path}.seq`),
    at: instant(raw.at, `${path}.at`),
    turn: nullable(id)(raw.turn, `${path}.turn`),
    body: BODIES[oneOf(KINDS)(raw.kind, `${path}.kind`)](raw, path),
  };
};

/** @type {import('./shape.js').Parse<Helper>} */
const helper = (value, path) => {
  const raw = record(value, path);
  return {
    helper: text(raw.helper, `${path}.helper`),
    role: text(raw.role, `${path}.role`),
    title: text(raw.title, `${path}.title`),
    end: nullable(oneOf(HELPER_ENDS))(raw.end, `${path}.end`),
    left: raw.left === undefined ? false : flag(raw.left, `${path}.left`),
  };
};

/** @type {import('./shape.js').Parse<WaitingWords>} */
const waitingWords = (value, path) => {
  const raw = record(value, path);
  return {
    key: text(raw.key, `${path}.key`),
    text: text(raw.text, `${path}.text`),
    saidAt: instant(raw.said_at, `${path}.said_at`),
    taken: flag(raw.taken, `${path}.taken`),
    pictures: wordPictures(raw.pictures, `${path}.pictures`),
    ...askedFor(raw.wish, `${path}.wish`),
    picturesNotTaken: nullable(flag)(raw.pictures_not_taken, `${path}.pictures_not_taken`) ?? false,
  };
};

/**
 * The page of steps an answer holds.
 * @param {unknown} body the parsed JSON
 * @returns {StepPage}
 * @throws {import('./shape.js').ContractError} when the answer is not of a page's shape
 */
export function parseSteps(body) {
  const raw = record(body, '$');
  return {
    steps: list(step)(raw.steps, '$.steps'),
    more: flag(raw.more, '$.more'),
    helpers: list(helper)(raw.helpers, '$.helpers'),
    ended: flag(raw.ended, '$.ended'),
    full: flag(raw.full, '$.full'),
    removed: flag(raw.removed, '$.removed'),
    words: nullable(waitingWords)(raw.words, '$.words'),
    changed: nullable(count)(raw.changed, '$.changed'),
  };
}
