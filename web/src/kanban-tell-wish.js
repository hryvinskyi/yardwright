// @ts-check
/**
 * Asking a run for a new session or for other agents together with words: what can be chosen, what comes
 * of a choice, how a form holds it, why words that ask for something still wait, and when a new session is
 * worth it. Pure: the form only draws what is said here.
 */

import { BACK_PUT_OFF } from './kanban-back-words.js';
import { LISTEN } from './kanban-control.js';
import { agentWords, titleOf } from './kanban-pairs.js';
import { repositoriesOf } from './kanban-start.js';
import { APART, MOST_SESSIONS, UNKNOWN_WHY, isOfBack } from './kanban-wishes.js';

/** @typedef {import('./kanban-wishes.js').Wish} Wish */
/** @typedef {import('./kanban-wishes.js').ReviewWish} ReviewWish */
/** @typedef {import('./kanban-item.js').Run} Run */
/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-control.js').Pair} Pair */
/** @typedef {import('./kanban-filled.js').Filled} Filled */
/** @typedef {import('./kanban-start.js').Obstacle} Obstacle */
/** @typedef {import('./kanban-steps.js').WaitingWords} WaitingWords */

/**
 * Where a run works, as far as anybody told.
 * @typedef {object} Whereabouts
 * @property {Pick<Run, 'machine'>} run
 * @property {import('./kanban-control.js').Known} control what the viewer's machines do
 * @property {readonly string[]} areas the full names of the areas of the item
 */

/** What a choice is judged by. @typedef {Whereabouts & { run: Pick<Run, 'agentSession' | 'wishes'> }} Ground */

/**
 * Agents that can be chosen.
 * @typedef {object} AgentRow
 * @property {Wish['agents']} agents what choosing them asks for
 * @property {string} title
 * @property {readonly string[]} says who they are, or why they cannot work
 * @property {boolean} out whether they are out of reach
 * @property {boolean} on whether they are chosen
 */

/**
 * What the form shows of a choice, and what goes with the words.
 * @typedef {object} Choice
 * @property {Wish} wish what is asked for
 * @property {string} label who goes on, and in which session
 * @property {{ rows: readonly AgentRow[], obstacle: Obstacle | null } | null} agents `null` when the yw of
 *   the run cannot change them; `obstacle` says why the machine offers none
 * @property {{ checked: boolean, fixed: boolean, words: string } | null} session `null` when the yw of the
 *   run cannot begin a new one
 * @property {string} leftOut why something that was chosen is not asked for; `''` when all of it is
 */

/** A part of the choices: which session, or which agents. @typedef {'session' | 'agents'} ChoicePart */

const FULL = `This run has had ${MOST_SESSIONS} sessions, the most it can have`;

/**
 * The checkout a run works in, as far as anybody told: one on its machine, of a repository that the areas
 * of the item are in when there is one.
 * @param {Whereabouts} where
 * @returns {Machine | null}
 */
export function checkoutOf({ run: { machine }, control: { machines }, areas }) {
  const there = machines.filter(({ id }) => id === machine?.id);
  const repositories = repositoriesOf(areas);
  return there.find(({ repository }) => repositories.includes(repository)) ?? there[0] ?? null;
}

/**
 * Why the machine of a run offers no other agents.
 * @param {Ground} ground
 * @param {Machine | null} checkout
 * @returns {Obstacle}
 */
function obstacleOf({ run: { machine }, control: { status } }, checkout) {
  if (checkout !== null) {
    return {
      words: checkout.agents.length === 0
        ? `${checkout.host} does not tell its agents, so no other can be chosen.`
        : `${checkout.host} names no other agents.`,
      remedy: null,
    };
  }
  if (status !== 'shown') {
    return {
      words: status === 'reading' ? 'Looking which agents this machine has…' : 'Which of your machines listen is not known now, so no other agent can be chosen.',
      remedy: null,
    };
  }
  return machine === null
    ? { words: 'The run did not say which machine it works on, so no other agent can be chosen.', remedy: null }
    : {
      words: `${machine.host} does not listen, so no other agent can be chosen.`,
      remedy: { words: 'To have it listen, run in its checkout:', command: LISTEN },
    };
}

/**
 * Whether agents work with another program than the one at work, which cannot go on with its session.
 * @param {Pair | undefined} pair
 * @param {Run['agentSession']} session
 */
const isOtherProgram = (pair, session) => pair !== undefined && pair.does !== null && session !== null
  && pair.does.program !== session.agent.program;

/**
 * Whether agents are the one that works now: of the same name, and set as it was started.
 * @param {Pair} pair
 * @param {Run['agentSession']} session
 */
const isAtWork = ({ profile, does }, session) => session !== null && does !== null
  && profile === session.profile && agentWords(does) === agentWords(session.agent);

/**
 * The agents to choose from. Those chosen last are among them also when the machine names them no more, so
 * that a person sees what they give up; there are none where the one at work is all there is.
 * @param {Wish['agents']} chosen
 * @param {Wish['agents']} last
 * @param {Pick<Run, 'agentSession' | 'wishes'>} run
 * @param {Machine | null} checkout
 * @returns {readonly AgentRow[]}
 */
function rowsOf(chosen, last, { agentSession, wishes }, checkout) {
  const pairs = checkout?.agents ?? [];
  /** @param {string | null} profile */
  const isOn = (profile) => chosen !== null && chosen.profile === profile;
  const named = pairs.filter((pair) => isOn(pair.profile) || !isAtWork(pair, agentSession)).map((pair) => {
    const needsMore = wishes?.isFull === true && isOtherProgram(pair, agentSession);
    return {
      agents: { profile: pair.profile },
      title: titleOf(pair.profile),
      says: pair.does === null
        ? [pair.why]
        : [agentWords(pair.does), ...(needsMore ? ['It needs a new session, and this run can have no more.'] : [])],
      out: needsMore || (pair.does === null && !isOn(pair.profile)),
      on: isOn(pair.profile),
    };
  });
  const gone = last === null || pairs.some(({ profile }) => profile === last.profile) ? [] : [{
    agents: last,
    title: titleOf(last.profile),
    says: checkout === null || pairs.length === 0 ? [] : [`${checkout.host} names no such agents any more.`],
    out: false,
    on: isOn(last.profile),
  }];
  const others = [...named, ...gone];
  return others.length === 0 ? [] : [{
    agents: null,
    title: 'The same agent',
    says: agentSession === null ? [] : [agentWords(agentSession.agent)],
    out: false,
    on: chosen === null,
  }, ...others];
}

/** Who goes on, at the beginning of a label. @param {Wish['agents']} agents */
function whoWords(agents) {
  if (agents === null) {
    return 'Same agent';
  }
  return agents.profile === null ? 'Usual agents' : `Agents called ${agents.profile}`;
}

/** What a new session means, or why it is not the person's to choose. @param {boolean} isFull @param {boolean} isForced */
function sessionWords(isFull, isForced) {
  if (isFull) {
    return `${FULL}, so it cannot begin another.`;
  }
  return isForced
    ? 'Another program cannot go on with this session, so it begins a new one.'
    : 'The agent begins anew: it is given the task, what was done and your words, and not the talk so far.';
}

/**
 * What comes of what is chosen for a run. Agents of another program begin a new session, whether that is
 * chosen or not. What cannot be asked of the run is left out.
 * @param {Wish} chosen
 * @param {Ground} ground
 * @param {Wish['agents']} [last] the agents chosen last, which can be given up by now
 * @returns {Choice}
 */
export function choiceOf(chosen, ground, last = chosen.agents) {
  const { run } = ground;
  const takes = run.wishes?.takes ?? [];
  const isFull = run.wishes?.isFull === true;
  const canBegin = takes.includes('new_session');
  const canChange = takes.includes('agents');
  const checkout = checkoutOf(ground);
  const needsNew = isOtherProgram(checkout?.agents.find(({ profile }) => profile === chosen.agents?.profile), run.agentSession);
  const agents = canChange && !(needsNew && isFull) ? chosen.agents : null;
  const isForced = agents !== null && needsNew;
  const newSession = canBegin && !isFull && (chosen.newSession || isForced);
  const rows = canChange ? rowsOf(agents, last, run, checkout) : [];
  const isOffering = rows.length > 0 && checkout !== null && checkout.agents.length > 0;
  const isNotUnderstood = (chosen.newSession && !canBegin) || (chosen.agents !== null && !canChange);
  const isTooMuch = isFull && (chosen.newSession || (chosen.agents !== null && needsNew));
  return {
    wish: { newSession, agents },
    label: `${whoWords(agents)}, ${newSession ? 'new' : 'same'} session`,
    agents: canChange ? { rows, obstacle: isOffering ? null : obstacleOf(ground, checkout) } : null,
    session: canBegin ? { checked: newSession, fixed: isFull || isForced, words: sessionWords(isFull, isForced) } : null,
    leftOut: leftOutWords(isNotUnderstood, isTooMuch),
  };
}

/** Why something that was chosen is not asked for. @param {boolean} isNotUnderstood @param {boolean} isTooMuch */
function leftOutWords(isNotUnderstood, isTooMuch) {
  if (isNotUnderstood) {
    return 'The yw that runs this cannot do what was asked for with these words, so that is left out.';
  }
  return isTooMuch ? `${FULL}, so a new one is not asked for.` : '';
}

/** The field of a form that holds what is asked for, once for each thing. */
const FIELD = 'wish';

/** What the field holds for a new session. */
const NEW_SESSION = 'new_session';

/** What the field holds for other agents begins so, and ends with the name of their profile. */
const AGENTS = 'agents:';

/** What the field holds when nothing is asked for: a form without the field says nothing of it. */
const NOTHING = 'nothing';

/** What a form holds of a wish. @param {Wish} wish @returns {import('./kanban-filled.js').Entries} */
export function wishEntries({ newSession, agents }) {
  const values = [...(newSession ? [NEW_SESSION] : []), ...(agents === null ? [] : [`${AGENTS}${agents.profile ?? ''}`])];
  return (values.length === 0 ? [NOTHING] : values).map((value) => [FIELD, value]);
}

/** What a filled form asks for. @param {Filled} filled @returns {Wish} */
export function wishIn(filled) {
  const values = filled.all(FIELD);
  const agents = values.find((value) => value.startsWith(AGENTS))?.slice(AGENTS.length);
  return { newSession: values.includes(NEW_SESSION), agents: agents === undefined ? null : { profile: agents === '' ? null : agents } };
}

/**
 * What a request says of what a form asks for: `null` takes away what was asked for with the words it
 * replaces, and a form without the field leaves that as it is.
 * @param {Filled} filled
 * @returns {{ wish?: { new_session?: true, agents?: { profile: string | null } } | null }}
 */
export function wishSent(filled) {
  if (filled.all(FIELD).length === 0) {
    return {};
  }
  const { newSession, agents } = wishIn(filled);
  return {
    wish: !newSession && agents === null
      ? null
      : { ...(newSession ? { new_session: true } : {}), ...(agents === null ? {} : { agents }) },
  };
}

/**
 * What a form begins with: what was chosen in it, and, when that was not chosen in a change of the words it
 * changes, what these ask for besides.
 * @param {Filled} typed
 * @param {Pick<WaitingWords, 'key' | 'wish'> | null} words the words it changes
 * @returns {Wish}
 */
export function startWish(typed, words) {
  const chosen = wishIn(typed);
  return words === null || typed.text('instead_of') === words.key
    ? chosen
    : { newSession: chosen.newSession || words.wish.newSession, agents: chosen.agents ?? words.wish.agents };
}

/** Why a machine puts off words that go on from where the run is. @typedef {Exclude<import('./kanban-wishes.js').WhyPutOff, import('./kanban-wishes.js').WhyNotBack>} WhyNotNow */

/** The agents that were asked for by a name, in the middle of a sentence. @param {Pick<Wish, 'agents'>} asked */
const askedByName = ({ agents }) => (agents === null || agents.profile === null ? null : `agents called “${agents.profile}”`);

/**
 * Why a machine did not take words, and what to do.
 * @type {Readonly<Record<WhyNotNow, (wish: Wish) => string>>}
 */
const PUT_OFF = Object.freeze({
  no_agents: (wish) => `This machine has no ${askedByName(wish) ?? 'usual agents'} any more. Choose others, or take it back.`,
  not_ready: (wish) => {
    const named = askedByName(wish);
    const who = named === null ? 'The usual agents of this machine cannot work now' : `The ${named} cannot work on this machine now`;
    return `${who}: their program is not ready there. Get it ready, choose others, or take it back.`;
  },
  too_many_sessions: () => `${FULL}, so the agent has not heard this. Change it to go on in the same session, or take it back.`,
  branches_apart: () => `${APART} Take this back, and say it again.`,
  other: () => `${UNKNOWN_WHY} Change it, or take it back.`,
});

/** Which reviewer cannot look, as the beginning of a sentence. @param {ReviewWish} asked @returns {string} */
function whoCannotLook(asked) {
  if (asked.agents === null) {
    return 'The reviewer of the run cannot work on this machine now';
  }
  const named = askedByName(asked);
  return named === null ? 'The usual reviewer of this machine cannot work now' : `The reviewer of the ${named} cannot work on this machine now`;
}

/**
 * Why a machine did not have a reviewer look, and what to do. A request for a review is not changed: it is
 * taken back, and another one is made.
 * @type {Readonly<Record<WhyNotNow, (asked: ReviewWish) => string>>}
 */
const REVIEW_PUT_OFF = Object.freeze({
  no_agents: (asked) => `This machine has no ${askedByName(asked) ?? 'usual agents'} any more. Take this back, and ask another reviewer.`,
  not_ready: (asked) => `${whoCannotLook(asked)}: its program is not ready there. Get it ready, or take this back and ask another reviewer.`,
  too_many_sessions: () => `${FULL}, so no reviewer looks at it. Take this back.`,
  branches_apart: () => `${APART} Take this back, and tell the agent what to work on. Then ask again.`,
  other: () => `${UNKNOWN_WHY} Take it back, and ask again.`,
});

/**
 * Why words wait that their machine saw and did not take; `null` when it did not say so of these, or when
 * they cannot be changed now.
 * @param {import('./kanban-wishes.js').RunWishes['putOff']} putOff
 * @param {Pick<WaitingWords, 'key' | 'wish' | 'forReviewer' | 'back'>} words
 * @param {import('./kanban-words.js').RoomOfWords} room
 * @param {string} run its key
 * @returns {string | null}
 */
export function putOffWords(putOff, { key, wish, forReviewer, back }, room, run) {
  if (putOff === null || putOff.key !== key || (room !== 'waits' && room !== 'rests')) {
    return null;
  }
  if (back !== null) {
    return BACK_PUT_OFF[putOff.why](run);
  }
  const why = isOfBack(putOff.why) ? 'other' : putOff.why;
  return forReviewer === null ? PUT_OFF[why](wish) : REVIEW_PUT_OFF[why](forReviewer);
}

/** From which part of its window on, in hundredths, a session is nearly full. */
const NEARLY_FULL = 80;

/**
 * Whether a new session is worth asking for: the one the agent works in is nearly full, or was made
 * shorter already, and something can be said to the run that asks for another.
 * @param {Pick<Run, 'agentSession' | 'wishes'>} run
 * @param {import('./kanban-words.js').Room} room
 * @returns {boolean}
 */
export function isNewSessionAdvised({ agentSession, wishes }, room) {
  if (room !== 'write' || agentSession === null || wishes === null || wishes.isFull || !wishes.takes.includes('new_session')) {
    return false;
  }
  const { context, shortened } = agentSession;
  return shortened > 0 || (context !== null && context.used * 100 >= context.window * NEARLY_FULL);
}
