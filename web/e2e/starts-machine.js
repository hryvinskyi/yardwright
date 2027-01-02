// @ts-check
/**
 * A machine that listens for its member while a case runs and says what a run can begin from there. A case
 * says what there is, and when the machine answers.
 */

import { answerSetupAsk, hearAll } from './machine-api.js';
import { CHECKOUT, MACHINE, keepsAsking } from './run-machine.js';

/** The commit that the pull requests show. */
export const HEAD = 'c0ffee00'.repeat(5);

/** An open pull request of bob's. @param {number} number @param {string} title @param {Record<string, unknown>} [over] */
export const pullOf = (number, title, over = {}) => ({
  pr: `acme/widgets#${number}`, title, author: 'bob', branch: `bob/${number}`, base: 'main', head: HEAD, is_own: false, is_draft: false, is_fork: false, ...over,
});

/** @typedef {ReturnType<typeof pullOf>} Pull */

/**
 * @typedef {object} StartsMachine
 * @property {Pull[]} pulls
 * @property {string} rest what of them is not told
 * @property {string | null} unread why the forge tells none
 * @property {readonly Record<string, unknown>[]} runs
 * @property {boolean} allRuns whether those are all it has
 * @property {boolean} answers whether it answers now; what it was asked waits for it
 * @property {string[]} asked the word of each question it answered, `''` for everything
 * @property {import('./machine-api.js').Order[]} orders what the board asks it to do, as it was last told
 * @property {() => Promise<void>} stop
 */

/**
 * What a search for a word finds; one that names a pull request, by its number or in full, finds that one.
 * @param {readonly Pull[]} pulls
 * @param {string} word
 */
function found(pulls, word) {
  const named = /^(?:#|acme\/widgets#)?(\d+)$/.exec(word)?.[1];
  return pulls.filter(({ pr, title }) => (named === undefined ? title.toLowerCase().includes(word.toLowerCase()) : pr === `acme/widgets#${named}`));
}

/**
 * What a machine tells of where a run can begin there.
 * @param {{ pulls: readonly Pull[], rest: string, unread: string | null, runs: readonly Record<string, unknown>[], allRuns: boolean }} has
 * @param {string} search
 */
export const startsSaid = ({ pulls, rest, unread, runs, allRuns }, search) => ({
  pulls: unread === null ? { listed: { pulls: found(pulls, search), rest } } : { unread: { why: unread } },
  branches: ['main', 'release/2'],
  all_branches: true,
  runs,
  all_runs: allRuns,
});

/**
 * Has a machine listen until it is stopped.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {{ checkout?: string, machine?: import('./machine-api.js').Machine, says?: Parameters<typeof hearAll>[4] }} [where] `says` is
 *   what else it says of itself
 * @returns {Promise<StartsMachine>}
 */
export async function offeringStarts(baseUrl, token, { checkout = CHECKOUT, machine: as = MACHINE, says = {} } = {}) {
  /** @type {StartsMachine} */
  const machine = { pulls: [], rest: 'nothing', unread: null, runs: [], allRuns: true, answers: true, asked: [], orders: [], stop: async () => stop() };
  /** @type {Set<number>} */
  const answered = new Set();
  const look = async () => {
    const { waiting, setupAsks } = await hearAll(baseUrl, token, checkout, as, { begins_from: true, ...says });
    machine.orders = waiting;
    for (const ask of setupAsks) {
      // The server tells of a question until its answer is there.
      if (ask.want !== 'starts' || !machine.answers || answered.has(ask.id)) {
        continue;
      }
      answered.add(ask.id);
      machine.asked.push(ask.search ?? '');
      await answerSetupAsk(baseUrl, token, checkout, ask.id, { starts: startsSaid(machine, ask.search ?? '') });
    }
  };
  const stop = await keepsAsking(look);
  return machine;
}
