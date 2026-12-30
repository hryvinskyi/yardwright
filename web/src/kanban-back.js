// @ts-check
/**
 * Having a run go back to an earlier place: from which of its answers and returns that is offered, and what
 * the form for it says before it is sent. Nothing is deleted by it: what came later is set aside, and the
 * run goes back to that in the same way. Pure: the form only draws what is said here.
 */

import { WHEN, answerAt, whenBack } from './kanban-back-words.js';
import { isWithPeople } from './kanban-runs.js';
import { sessionTitle } from './kanban-run-sessions.js';
import { isSamePlace, placeIn, turnAt } from './kanban-turns.js';
import { FULL_OF_SESSIONS } from './kanban-wishes.js';
import { roomOfWords, roomToSay } from './kanban-words.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-item.js').Run} Run */
/** @typedef {import('./kanban-turns.js').Place} Place */
/** @typedef {import('./kanban-turns.js').Turn} Turn */
/** @typedef {import('./kanban-whose.js').RunClaim} RunClaim */

/** What waits for a run, as far as it stands in the way. @typedef {Pick<import('./kanban-steps.js').WaitingWords, 'taken' | 'back'>} Words */

/**
 * From where the run can go back now, by the numbers of the turns and of the returns, or why only later.
 * @typedef {{ kind: 'can', turns: ReadonlySet<number>, returns: ReadonlySet<number> } | { kind: 'later', why: string }} BackAsk
 */

/** @type {BackAsk} */
const LATER = Object.freeze({ kind: 'later', why: tr('You can go back once nothing else waits for the run.') });

/** @param {Turn} turn */
const isInForce = ({ leftTalk, leftWork }) => !leftTalk && !leftWork;

/**
 * The turns there is something to go back to: every one but the last while that is in force, from where the
 * run goes on by itself.
 * @param {readonly Turn[]} turns
 */
const offeredOf = (turns) => turns.filter((turn, at) => at < turns.length - 1 || !isInForce(turn));

/**
 * Whether going back is offered in each room; nothing where the run hears an answer first, or nothing more.
 * @type {Readonly<Record<import('./kanban-words.js').Room, 'can' | 'later' | null>>}
 */
const OFFERS = Object.freeze({
  write: 'can',
  waits: 'later',
  rests: 'later',
  taken: 'later',
  held: null,
  asks: null,
  unheard: null,
  gone: null,
  over: null,
});

/**
 * Whether a run can go back now; `null` when its yw cannot do that, when it is to go back already, when there
 * is no place to go back to, and when the run hears nothing more.
 * @param {Pick<Run, 'standing' | 'ended' | 'wishes' | 'turns' | 'returns'>} run
 * @param {Words | null} words what waits for the run
 * @param {RunClaim} claim
 * @returns {BackAsk | null}
 */
export function backAskOf(run, words, claim) {
  const turns = offeredOf(run.turns);
  if (run.wishes?.takes.includes('back') !== true || (words !== null && words.back !== null) || turns.length + run.returns.length === 0) {
    return null;
  }
  const offer = OFFERS[words === null ? roomToSay(run, claim) : roomOfWords(run, words, claim)];
  return offer === 'can'
    ? { kind: 'can', turns: new Set(turns.map(({ number }) => number)), returns: new Set(run.returns.map(({ number }) => number)) }
    : offer && LATER;
}

/**
 * The place offered at a step, where there is one.
 * @param {Pick<import('./kanban-steps.js').Step, 'turn' | 'body'>} step
 * @param {Extract<BackAsk, { kind: 'can' }>} ask
 * @returns {Place | null}
 */
function placeOf({ turn, body }, { turns, returns }) {
  if (body.kind === 'went_back') {
    return returns.has(body.number) ? { kind: 'return', number: body.number } : null;
  }
  return turn !== null && turns.has(turn) ? { kind: 'turn', number: turn } : null;
}

/**
 * The places offered at the steps of a run, by the numbers of these: at the one that ended a turn, and where
 * the run went back.
 * @param {BackAsk | null} ask
 * @param {readonly import('./kanban-steps.js').Step[]} steps
 * @returns {ReadonlyMap<number, Place>}
 */
export function placesAt(ask, steps) {
  if (ask?.kind !== 'can') {
    return new Map();
  }
  return new Map(steps.flatMap(({ seq, turn, body }) => {
    const place = placeOf({ turn, body }, ask);
    return place === null ? [] : [/** @type {const} */ ([seq, place])];
  }));
}

/**
 * What a form to go back is judged by.
 * @typedef {object} Asking
 * @property {Run | null} run `null` once the item has no such run
 * @property {RunClaim} claim
 * @property {import('./kanban-runs.js').Tended} tended
 * @property {Words | null} words what waits for the run
 * @property {readonly import('./kanban-steps.js').Step[]} steps those that are read
 * @property {Place | null} place
 * @property {boolean} withFiles whether the files are to come back too
 */

/**
 * Where the run goes back to, to tell it from other places: when that was, in which session where there are
 * several, and how the answer begins, `''` when that is not read.
 * @typedef {{ at: Date | null, session: string | null, begins: string }} Where
 */

/**
 * What the form says.
 * @typedef {object} BackForm
 * @property {Where} where
 * @property {string | null} whyNoFiles why the files cannot come back; `null` when they can
 * @property {readonly string[]} says what comes of it, a paragraph each
 * @property {boolean} goesOn whether the run is to go on in the same press
 * @property {string | null} stops why it cannot be sent
 */

const OTHERS_CAME_IN = tr('Work of others came into the branch since, or its base was written anew. That would be lost if the files came back.');

const WITH_FILES = Object.freeze([
  tr('The files become again what they were there. That is a new commit when it changes anything, and the work of now stays in the history of the branch.'),
  tr('What git does not keep is not touched.'),
]);

const WITHOUT_FILES = Object.freeze([tr('The files stay as they are now, with all the work in them.')]);

/**
 * What the agent remembers from there. The last answer of a session is where that session can go on, unless
 * its agent is at work in it: then more comes after it. It is not known for a turn the run does not name.
 * @typedef {'same' | 'new' | 'unknown'} Memory
 */

/** @type {Readonly<Record<Memory, string>>} */
const REMEMBERS = Object.freeze({
  same: tr('The same talk goes on. The agent remembers it up to there, and not what was said after it.'),
  new: tr('A new session begins. Its agent is told what was said and done up to there, and not what was said after it.'),
  unknown: tr('The agent does not remember what was said after it.'),
});

/** @param {Run} run @param {Turn | null} turn the one it goes on after @returns {Memory} */
function memoryOf({ standing, turns, agentSession }, turn) {
  if (turn === null) {
    return 'unknown';
  }
  if (turns.some(({ number, session }) => session === turn.session && number > turn.number)) {
    return 'new';
  }
  return turn.session === agentSession?.number && !isWithPeople(standing) ? 'unknown' : 'same';
}

/** What is set aside; `null` when nothing came after the place. @param {Run} run @param {Place} place @returns {string | null} */
function asideWords({ turns }, { kind, number }) {
  if (kind === 'return') {
    return tr('What came after you went back is set aside, and what you had set aside then counts again. All of it stays in the steps.');
  }
  if (turns.some((one) => one.number === number && one.leftTalk)) {
    return tr('What came after it is set aside. It stays in the steps, and you can go back to it the same way.');
  }
  const after = turns.filter((one) => one.number > number);
  if (after.length === 0) {
    return null;
  }
  const later = after.filter(({ leftTalk }) => !leftTalk).length;
  if (later === 0) {
    return tr('What came after it is set aside already.');
  }
  return trCount(
    '{count} later answer of the agent is set aside. It stays in the steps, and you can go back to it the same way.',
    '{count} later answers of the agent are set aside. They stay in the steps, and you can go back to them the same way.',
    later,
  );
}

const DROPPED = tr('What you said last is dropped, since the agent has not worked on it. Say it again here if it still holds.');

/**
 * Whether the run heard words that no answer came after. Of steps that end before the last answer of the
 * run, as those of an earlier session do, it is not known.
 * @param {Run} run
 * @param {Asking['steps']} steps
 */
function hasUnworked({ turns }, steps) {
  const answer = steps.filter(({ turn }) => turn !== null).at(-1);
  if (answer?.turn !== turns.at(-1)?.number) {
    return false;
  }
  const since = answer === undefined ? steps : steps.slice(steps.indexOf(answer) + 1);
  return since.some(({ body }) => body.kind === 'told' && body.forReviewer === null);
}

const OVER = tr('The run is over, so nobody can go on from there.');

/**
 * Why a run that can be told nothing does not go back.
 * @type {Readonly<Record<import('./kanban-words.js').RoomToSay, string | null>>}
 */
const DEAF = Object.freeze({
  write: null,
  asks: tr('The agent asked you something. Answer that first.'),
  gone: tr('The run has no claim on the item any more, so it cannot go back.'),
  over: OVER,
});

/**
 * Why a run cannot go back there; `null` when it can. What this very form asked for and waits by now is
 * nothing in the way.
 * @param {Run} run
 * @param {Pick<Asking, 'claim' | 'words' | 'place'>} asking
 * @param {{ isNamed: boolean, memory: Memory }} found
 * @returns {string | null}
 */
function stopsOf(run, { claim, words, place }, { isNamed, memory }) {
  const deaf = DEAF[roomToSay(run, claim)];
  if (deaf !== null) {
    return deaf;
  }
  if (run.wishes?.takes.includes('back') !== true) {
    return tr('The yw that runs this cannot go back to an earlier answer.');
  }
  if (words !== null && !(words.back !== null && isSamePlace(words.back.to, place))) {
    return tr('Something else waits for the run. You can go back once nothing does.');
  }
  if (!isNamed) {
    return tr('The run does not name this place any more, so it cannot go back there. Choose a later one.');
  }
  return run.wishes.isFull && memory === 'new'
    ? tr('{full}, and from here a new one would begin. Choose the last answer of a session.', { full: FULL_OF_SESSIONS })
    : null;
}

/** @type {Where} */
const NOWHERE = Object.freeze({ at: null, session: null, begins: '' });

/**
 * What the form to go back says.
 * @param {Asking} asking
 * @returns {BackForm}
 */
export function formOfBack({ run, tended, steps, withFiles, ...asking }) {
  if (run === null) {
    return { where: NOWHERE, whyNoFiles: null, says: [], goesOn: false, stops: OVER };
  }
  const { place } = asking;
  const named = place === null ? undefined : (place.kind === 'turn' ? run.turns : run.returns).find(({ number }) => number === place.number);
  const turn = place === null ? null : turnAt(run, place);
  const memory = memoryOf(run, turn);
  const stops = stopsOf(run, asking, { isNamed: named !== undefined, memory });
  if (place === null || named === undefined) {
    return { where: NOWHERE, whyNoFiles: null, says: [], goesOn: false, stops };
  }
  const when = whenBack(run, tended);
  const aside = asideWords(run, place);
  // An agent at work answers what it was told before the run goes back.
  const drops = when !== 'after this' && hasUnworked(run, steps);
  return {
    where: {
      at: named.at,
      session: turn === null || run.sessions.length < 2 ? null : sessionTitle(run, turn.session),
      begins: answerAt(run, place, steps),
    },
    whyNoFiles: named.canBring ? null : OTHERS_CAME_IN,
    says: [
      REMEMBERS[memory],
      ...(aside === null ? [] : [aside]),
      ...(drops ? [DROPPED] : []),
      ...(withFiles && named.canBring ? WITH_FILES : WITHOUT_FILES),
      WHEN[when],
    ],
    goesOn: when === 'at once',
    stops,
  };
}

/** The fields of the form: where the run goes back to, whether its files do too, and that it is to go on. */
export const FIELDS = Object.freeze({ to: 'to', files: 'files', goesOn: 'goes_on' });

/**
 * What a request to go back holds; `null` when the form names no place.
 * @param {import('./kanban-filled.js').Filled} filled
 * @returns {{ text: string, wish: { back: { turn: number, files: boolean } | { return: number, files: boolean } } } | null}
 */
export function backSent(filled) {
  const place = placeIn(filled.text(FIELDS.to));
  if (place === null) {
    return null;
  }
  const files = filled.text(FIELDS.files) !== '';
  const { kind, number } = place;
  return { text: filled.text('text'), wish: { back: kind === 'turn' ? { turn: number, files } : { return: number, files } } };
}
