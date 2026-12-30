// @ts-check
/**
 * What the viewer can ask of a run of theirs together with their words, as the server tells it, parsed:
 * that its agent goes on in a new session, or that other agents do, or that a reviewer looks at its pull
 * request, or that the run goes back to an earlier place; what the yw of the run can do of that, and which
 * words its machine did not take. Pure.
 */

import { goingBack } from './kanban-turns.js';
import { list, nullable, record, text } from './shape.js';
import { tr } from './translate.js';

/** One thing that can be asked for. @typedef {'new_session' | 'agents' | 'review' | 'back'} WishKind */

/**
 * What is asked for with words.
 * @typedef {object} Wish
 * @property {boolean} newSession
 * @property {{ profile: string | null } | null} agents those that are to go on, by the name of their
 *   profile, `null` for the usual ones of the machine; without any, the one that works now does
 */

/** Nothing: the same agent goes on in the same session. @type {Readonly<Wish>} */
export const NO_WISH = Object.freeze({ newSession: false, agents: null });

/**
 * That a reviewer looks at the pull request: the words go to them then, and not to the agent.
 * @typedef {object} ReviewWish
 * @property {{ profile: string | null } | null} agents those whose reviewer looks, by the name of their
 *   profile, `null` for the usual ones of the machine; without any nobody was chosen, and the reviewer of the
 *   run looks, or the usual one of its machine when the run has none
 */

/**
 * What is asked for with words: something of how the work goes on, or a review, or to go back, and nothing
 * beside either of these two.
 * @typedef {{ wish: Wish, forReviewer: ReviewWish | null, back: import('./kanban-turns.js').GoingBack | null }} AskedFor
 */

/**
 * Why a machine did not take words. The branches are apart when the run has work beside what its pull
 * request shows, which it has to bring together first.
 * @typedef {'no_agents' | 'not_ready' | 'too_many_sessions' | 'branches_apart' | 'other' | WhyNotBack} WhyPutOff
 */

/**
 * Why a machine did not have a run go back: a git holds the index of its worktree, or, of its files, one that
 * git does not keep lies in the way, a submodule was at another commit, the commit that held them is gone, or
 * work of others came in.
 * @typedef {'tree_locked' | 'file_in_the_way' | 'submodule_moved' | 'commit_gone' | 'others_came_in'} WhyNotBack
 */

/**
 * What the machine of a run says of what can be asked with words.
 * @typedef {object} RunWishes
 * @property {readonly WishKind[]} takes what its yw can do
 * @property {boolean} isFull whether the run can have no more sessions
 * @property {{ key: string, why: WhyPutOff } | null} putOff the words it saw last and did not take, by the
 *   key they were sent under
 */

/** The most sessions a run can have. */
const MOST_SESSIONS = 100;

/** That a run can have no more sessions, as the beginning of a sentence. */
export const FULL_OF_SESSIONS = tr('This run has had {most} sessions, the most it can have', { most: MOST_SESSIONS });

/** What stands in the way while the branches of a run are apart. */
export const APART = tr('The run has work beside what the pull request shows. It has to bring the two together first.');

/** What is said of a reason that came from a newer yw. */
export const UNKNOWN_WHY = tr('This machine did not take this, and did not say why in words this page knows.');

/** @type {readonly WishKind[]} */
const KINDS = ['new_session', 'agents', 'review', 'back'];

/** @type {readonly WhyNotBack[]} */
const OF_BACK = ['tree_locked', 'file_in_the_way', 'submodule_moved', 'commit_gone', 'others_came_in'];

/** @type {readonly WhyPutOff[]} */
const WHYS = ['no_agents', 'not_ready', 'too_many_sessions', 'branches_apart', ...OF_BACK];

/** Whether only words to go back by are put off so. @param {WhyPutOff} why @returns {why is WhyNotBack} */
export const isOfBack = (why) => OF_BACK.some((one) => one === why);

/** Agents, by the name of their profile. @type {import('./shape.js').Parse<{ profile: string | null }>} */
const chosenAgents = (value, path) => ({ profile: nullable(text)(record(value, path).profile, `${path}.profile`) });

/**
 * What is asked for with words; the server leaves the field out for nothing. Words that go to somebody
 * else than the agent ask nothing of it, also when this page does not know to whom.
 * @type {import('./shape.js').Parse<AskedFor>}
 */
export const askedFor = (value, path) => {
  const raw = nullable(record)(value, path);
  if (raw === null) {
    return { wish: NO_WISH, forReviewer: null, back: null };
  }
  const agents = nullable(chosenAgents)(raw.agents, `${path}.agents`);
  const to = nullable(text)(raw.to, `${path}.to`);
  const back = nullable(goingBack)(raw.back, `${path}.back`);
  return {
    wish: to === null && back === null ? { newSession: raw.new_session === true, agents } : NO_WISH,
    forReviewer: to === 'reviewer' ? { agents } : null,
    back,
  };
};

/**
 * What a run can be asked for, out of what its machine tells of its sessions. A kind and a reason that are
 * not known here come from a newer yw: the one is not offered, the other is `other`.
 * @type {import('./shape.js').Parse<RunWishes>}
 */
export const runWishes = (value, path) => {
  const raw = record(value, path);
  const takes = nullable(list(text))(raw.takes, `${path}.takes`) ?? [];
  return {
    takes: KINDS.filter((kind) => takes.includes(kind)),
    isFull: list(record)(raw.list, `${path}.list`).length >= MOST_SESSIONS,
    putOff: nullable((putOff, at) => {
      const { key, why } = record(putOff, at);
      const said = text(why, `${at}.why`);
      return { key: text(key, `${at}.key`), why: WHYS.find((known) => known === said) ?? 'other' };
    })(raw.put_off, `${path}.put_off`),
  };
};

/** Whether two ask for the same. @param {Wish} one @param {Wish} other */
export const isSameWish = (one, other) => one.newSession === other.newSession
  && (one.agents === null) === (other.agents === null)
  && one.agents?.profile === other.agents?.profile;

/** What is asked for, in a sentence of its own; `''` for nothing. @param {Wish} asked @returns {string} */
export function wishWords({ newSession, agents }) {
  if (agents === null) {
    return newSession ? tr('In a new session.') : '';
  }
  const { profile } = agents;
  if (profile === null) {
    return newSession ? tr('In a new session, with the usual agents of its machine.') : tr('With the usual agents of its machine.');
  }
  return newSession ? tr('In a new session, with the agents called {profile}.', { profile }) : tr('With the agents called {profile}.', { profile });
}

/** Who is asked to look, in a sentence of its own. @param {ReviewWish} asked @returns {string} */
export function reviewerWords({ agents }) {
  if (agents === null) {
    return tr('By the reviewer of the run, or by the usual one of its machine when the run has none.');
  }
  return agents.profile === null ? tr('By the usual reviewer of its machine.') : tr('By the reviewer of the agents called {profile}.', { profile: agents.profile });
}

/** Whether the files go back too. @param {boolean} files */
export const filesWords = (files) => (files ? tr('with its files') : tr('without its files'));

/** @type {Readonly<Record<import('./kanban-turns.js').Place['kind'], string>>} */
const WHERE = Object.freeze({ turn: tr('an earlier answer'), return: tr('where it was before') });

/** A place in the middle of a sentence. @param {import('./kanban-turns.js').Place | null} to */
export const whereWords = (to) => (to === null ? tr('an earlier place') : WHERE[to.kind]);

/** That a run is to go back, in a sentence of its own. @param {import('./kanban-turns.js').GoingBack} asked @returns {string} */
export const goingBackWords = ({ to, files }) => tr('Going back to {where}, {files}.', { where: whereWords(to), files: filesWords(files) });

/** What is asked for with words, whoever they go to; `''` for nothing. @param {AskedFor} asked @returns {string} */
export function askedWords({ wish, forReviewer, back }) {
  if (back !== null) {
    return goingBackWords(back);
  }
  return forReviewer === null ? wishWords(wish) : reviewerWords(forReviewer);
}
