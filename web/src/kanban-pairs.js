// @ts-check
/**
 * The pairs of agents a machine has for a run, one that does the work and one that reviews it, if
 * anybody does: who they are, which of them the claim form offers, and why no run can be started with the
 * ones chosen; and which reviewers can be asked for a review, and why one cannot. Pure.
 */

/** @typedef {import('./kanban-control.js').Pair} Pair */

/**
 * Agents to choose: the profile they are named by, `null` for those the machine is set to, what is
 * said of them, and whether they are out of reach.
 * @typedef {{ profile: string | null, says: readonly string[], out: boolean }} PairChoice
 */

/** What agents are called: by their profile, and the usual ones of a machine have none. @param {string | null} profile @returns {string} */
export const titleOf = (profile) => profile ?? 'As the machine is set';

/** Who an agent is: its program, and the model and the effort it is given. @param {import('./kanban-control.js').Agent} agent @returns {string} */
export const agentWords = ({ program, model, effort }) => [program, model, effort].filter((word) => word !== null).join(' · ');

/** Who reviews the work, or that nobody does. @param {Pick<Pair, 'reviews' | 'unreviewed'>} pair @returns {string} */
const reviewWords = ({ reviews, unreviewed }) => {
  if (reviews !== null) {
    return `Review: ${agentWords(reviews)}`;
  }
  return unreviewed === null ? 'Review: nobody' : `Review: nobody, so a run that has a review cannot start. ${unreviewed}`;
};

/**
 * Who the two agents are, each on a line of its own, or why no run can work with them.
 * @param {Pair} pair
 * @returns {readonly string[]}
 */
export const pairWords = (pair) => (pair.why === null ? [`Work: ${agentWords(pair.does)}`, reviewWords(pair)] : [pair.why]);

/**
 * Whether the machine names `chosen`, or it is what the machine is set to.
 * @param {readonly Pair[]} pairs
 * @param {string | null} chosen
 * @returns {boolean}
 */
const isNamed = (pairs, chosen) => chosen === null || pairs.some(({ profile }) => profile === chosen);

/**
 * Whether there is a choice of agents: the machine names more than one pair, or not the chosen one.
 * @param {readonly Pair[]} pairs
 * @param {string | null} chosen
 * @returns {boolean}
 */
export const isChoice = (pairs, chosen) => pairs.length > 1 || !isNamed(pairs, chosen);

/**
 * The agents to choose from. Those the machine is set to are among them also where it tells nothing
 * of them.
 * @param {readonly Pair[]} pairs
 * @param {string | null} chosen
 * @returns {readonly PairChoice[]}
 */
export const pairChoices = (pairs, chosen) => (pairs.length === 0
  ? [{ profile: null, says: [], out: false }]
  : pairs.map((pair) => ({ profile: pair.profile, says: pairWords(pair), out: pair.why !== null && pair.profile !== chosen })));

/**
 * Why no run can be started with the agents chosen on a machine; `null` when one can. A machine that
 * tells nothing of its agents gives a run its own.
 * @param {import('./kanban-control.js').Machine} machine
 * @param {string | null} profile
 * @returns {string | null}
 */
export function pairStops({ host, agents }, profile) {
  const others = agents.length === 0 || agents.some(({ why }) => why === null) ? ' Choose other agents.' : '';
  const pair = agents.find((one) => one.profile === profile);
  if (pair !== undefined) {
    return pair.why === null ? null : `${pair.why}${others}`;
  }
  if (profile === null) {
    return null;
  }
  return agents.length === 0
    ? `${host} does not tell its agents any more.${others}`
    : `${host} names no profile ${profile} any more.${others}`;
}

/** Why the reviewer of a pair cannot be asked; `null` when it can. @param {Pair} pair @returns {string | null} */
const noReviewer = (pair) => {
  if (pair.why !== null) {
    return pair.why;
  }
  return pair.reviews === null ? pair.unreviewed ?? 'Nobody reviews the work of these agents.' : null;
};

/**
 * The reviewers to choose from, by the profile of the agents whose work they review.
 * @param {readonly Pair[]} pairs
 * @returns {readonly PairChoice[]}
 */
export const reviewerChoices = (pairs) => pairs.map((pair) => {
  const why = noReviewer(pair);
  return {
    profile: pair.profile,
    says: [...(why === null ? [] : [why]), ...(why !== null || pair.reviews === null ? [] : [agentWords(pair.reviews)])],
    out: why !== null,
  };
});

/**
 * The reviewer a choice begins with: the usual one of the machine, or else the first that can look.
 * @param {readonly Pair[]} pairs
 * @returns {string | null | undefined} by the profile; `undefined` when none can look
 */
export function firstReviewer(pairs) {
  const able = pairs.filter((pair) => noReviewer(pair) === null);
  return (able.find(({ profile }) => profile === null) ?? able[0])?.profile;
}

/**
 * Why no review can be asked of the reviewer chosen on a machine; `null` when one can. Where a machine tells
 * nothing of its agents nobody can be chosen, and a review is asked for all the same: the reviewer of the run
 * looks, or the usual one of the machine when the run has none.
 * @param {Pick<import('./kanban-control.js').Machine, 'host' | 'agents'>} machine
 * @param {string | null | undefined} profile
 * @returns {string | null}
 */
export function reviewerStops({ host, agents }, profile) {
  if (agents.length === 0) {
    return null;
  }
  if (firstReviewer(agents) === undefined) {
    return `No agents on ${host} have a reviewer.`;
  }
  const pair = agents.find((one) => one.profile === profile);
  const why = pair === undefined ? `${host} names no profile ${profile ?? ''} any more.` : noReviewer(pair);
  return why === null ? null : `${why} Choose another reviewer.`;
}
