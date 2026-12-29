// @ts-check
/**
 * What the viewer can ask of a run of theirs together with their words, as the server tells it, parsed:
 * that its agent goes on in a new session, or that other agents do; what the yw of the run can do of that,
 * and which words its machine did not take. Pure.
 */

import { list, nullable, record, text } from './shape.js';

/** One thing that can be asked for. @typedef {'new_session' | 'agents'} WishKind */

/**
 * What is asked for with words.
 * @typedef {object} Wish
 * @property {boolean} newSession
 * @property {{ profile: string | null } | null} agents those that are to go on, by the name of their
 *   profile, `null` for the usual ones of the machine; without any, the one that works now does
 */

/** Nothing: the same agent goes on in the same session. @type {Readonly<Wish>} */
export const NO_WISH = Object.freeze({ newSession: false, agents: null });

/** Why a machine did not take words. @typedef {'no_agents' | 'not_ready' | 'too_many_sessions' | 'other'} WhyPutOff */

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
const KINDS = ['new_session', 'agents'];

/** @type {readonly WhyPutOff[]} */
const WHYS = ['no_agents', 'not_ready', 'too_many_sessions'];

/** What is asked for with words; the server leaves the field out for nothing. @type {import('./shape.js').Parse<Wish>} */
export const wish = (value, path) => {
  const raw = nullable(record)(value, path);
  return raw === null ? NO_WISH : {
    newSession: raw.new_session === true,
    agents: nullable((agents, at) => ({ profile: nullable(text)(record(agents, at).profile, `${at}.profile`) }))(raw.agents, `${path}.agents`),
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
