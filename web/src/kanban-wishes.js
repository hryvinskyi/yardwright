// @ts-check
/**
 * What the viewer can ask of a run of theirs together with their words, as the server tells it, parsed:
 * that its agent goes on in a new session, or that other agents do, or that a reviewer looks at its pull
 * request; what the yw of the run can do of that, and which words its machine did not take. Pure.
 */

import { list, nullable, record, text } from './shape.js';

/** One thing that can be asked for. @typedef {'new_session' | 'agents' | 'review'} WishKind */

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
 *   profile, `null` for the usual ones of the machine; without any nobody was chosen, and the usual one does
 */

/**
 * What is asked for with words: something of how the work goes on, or a review and nothing of that.
 * @typedef {{ wish: Wish, forReviewer: ReviewWish | null }} AskedFor
 */

/**
 * Why a machine did not take words. The branches are apart when the run has work beside what its pull
 * request shows, which it has to bring together first.
 * @typedef {'no_agents' | 'not_ready' | 'too_many_sessions' | 'branches_apart' | 'other'} WhyPutOff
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
export const MOST_SESSIONS = 100;

/** @type {readonly WishKind[]} */
const KINDS = ['new_session', 'agents', 'review'];

/** @type {readonly WhyPutOff[]} */
const WHYS = ['no_agents', 'not_ready', 'too_many_sessions', 'branches_apart'];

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
    return { wish: NO_WISH, forReviewer: null };
  }
  const agents = nullable(chosenAgents)(raw.agents, `${path}.agents`);
  const to = nullable(text)(raw.to, `${path}.to`);
  return {
    wish: to === null ? { newSession: raw.new_session === true, agents } : NO_WISH,
    forReviewer: to === 'reviewer' ? { agents } : null,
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

/** @param {{ profile: string | null }} agents */
const withAgents = ({ profile }) => (profile === null ? 'with the usual agents of its machine' : `with the agents called ${profile}`);

/** What is asked for, in a sentence of its own; `''` for nothing. @param {Wish} asked @returns {string} */
export function wishWords({ newSession, agents }) {
  const words = [...(newSession ? ['in a new session'] : []), ...(agents === null ? [] : [withAgents(agents)])].join(', ');
  return words === '' ? '' : `${words.charAt(0).toUpperCase()}${words.slice(1)}.`;
}

/** Who is asked to look, in a sentence of its own. @param {ReviewWish} asked @returns {string} */
export function reviewerWords({ agents }) {
  if (agents === null) {
    return 'By the reviewer of the run, or by the usual one of its machine when the run has none.';
  }
  return agents.profile === null ? 'By the usual reviewer of its machine.' : `By the reviewer of the agents called ${agents.profile}.`;
}

/** What is asked for with words, whoever they go to; `''` for nothing. @param {AskedFor} asked @returns {string} */
export const askedWords = ({ wish, forReviewer }) => (forReviewer === null ? wishWords(wish) : reviewerWords(forReviewer));
