// @ts-check
/**
 * A machine that listens for its member while a case runs and answers what they ask of how its runs
 * work. A case says what the file of the machine holds, and what comes of a change. It listens no more once it
 * is asked for that, until a case has it listen again.
 */

import { answerSetupAsk, hearAll, leaves } from './machine-api.js';
import { CHECKOUT, MACHINE, keepsAsking } from './run-machine.js';

/** An agent as the machine tells it. @param {string | null} program @param {Record<string, unknown>} [over] */
export const agent = (program, over = {}) => ({ program: program === null ? 'any' : { named: program }, model: null, effort: null, is_timed: false, ...over });

/** What the file of a machine says. @param {Record<string, unknown>} [over] @returns {Record<string, unknown>} */
export const setup = (over = {}) => ({
  implementer: agent('alpha', { model: 'alpha-large', effort: 'high' }),
  reviewer: agent(null),
  profiles: { careful: { implementer: null, reviewer: agent('beta', { effort: 'high' }) } },
  pipeline: 'feature',
  base: { remote: { remote: 'origin', branch: 'main' } },
  branch_prefix: null,
  pull_request: { describe: false, draft: false, template: 'none', own_template: 'absent' },
  ...over,
});

/** The setup as it stands. @param {Record<string, unknown>} says what the file says @param {Record<string, unknown>} [over] */
export const stands = (says, over = {}) => ({
  setup: says,
  digest: 'a'.repeat(64),
  programs: [
    { id: 'alpha', name: 'Alpha', efforts: ['low', 'high', 'most'], is_explicit: false },
    { id: 'beta', name: 'Beta', efforts: ['low', 'high'], is_explicit: false },
  ],
  pipelines: { feature: { fit: 'Feature' }, quick: { fit: 'No review' } },
  described: [],
  made: [],
  ...over,
});

/**
 * @typedef {object} SetupMachine
 * @property {Record<string, unknown>} says what it says of itself when it asks what is wanted
 * @property {unknown} read what it answers whoever asks how its runs work
 * @property {(ask: Extract<import('./machine-api.js').SetupAsk, { want: 'change' }>) => unknown} change what it answers to a
 *   change; `undefined` for nothing
 * @property {Extract<import('./machine-api.js').SetupAsk, { want: 'change' }>[]} asked the changes, in order
 * @property {string | null} program the yw that listens, as it names itself
 * @property {boolean} isEnded whether it was asked to listen no more, and does not
 * @property {() => Promise<void>} stop
 */

/**
 * Has the machine listen until it is stopped.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @returns {Promise<SetupMachine>}
 */
export async function setUp(baseUrl, token) {
  /** @type {SetupMachine} */
  const machine = {
    says: { shows_setup: true },
    read: { stands: stands(setup()) },
    change: () => undefined,
    asked: [],
    program: null,
    isEnded: false,
    stop: async () => stop(),
  };
  const stop = await keepsAsking(async () => {
    if (machine.isEnded) {
      return;
    }
    const { setupAsks } = await hearAll(baseUrl, token, CHECKOUT, MACHINE, machine.says, machine.program);
    for (const ask of setupAsks) {
      if (ask.want === 'read') {
        await answerSetupAsk(baseUrl, token, CHECKOUT, ask.id, machine.read);
        continue;
      }
      if (ask.want === 'end') {
        await answerSetupAsk(baseUrl, token, CHECKOUT, ask.id, 'ends');
        await leaves(baseUrl, token, CHECKOUT);
        machine.isEnded = true;
        return;
      }
      if (ask.want !== 'change') {
        continue;
      }
      machine.asked.push(ask);
      const answer = machine.change(ask);
      if (answer !== undefined) {
        await answerSetupAsk(baseUrl, token, CHECKOUT, ask.id, answer);
      }
    }
  });
  return machine;
}
