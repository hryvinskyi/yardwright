// @ts-check
/**
 * A machine that listens for its member while a case runs and names the files of its trees to them. A case
 * says which there are and how many of them it tells at once.
 */

import { answerAsk, answerSetupAsk, hearAll } from './machine-api.js';
import { CHECKOUT, MACHINE, keepsAsking } from './run-machine.js';

/**
 * @typedef {object} FilesMachine
 * @property {string[]} names what its trees hold, in its order
 * @property {number} most how many of them it tells at once
 * @property {boolean} answers whether it answers now; what it was asked waits for it
 * @property {string[]} asked the word of each question it answered, `''` for every file
 * @property {() => Promise<void>} stop
 */

/**
 * Has a machine listen until it is stopped.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {readonly string[]} names
 * @param {{ checkout?: string, machine?: import('./machine-api.js').Machine, repository?: string }} [where]
 * @returns {Promise<FilesMachine>}
 */
export async function namingFiles(baseUrl, token, names, { checkout = CHECKOUT, machine: as = MACHINE, repository = 'api' } = {}) {
  /** @type {FilesMachine} */
  const machine = { names: [...names], most: 5000, answers: true, asked: [], stop: async () => stop() };
  /** @type {Set<number>} */
  const answered = new Set();
  /** @param {number} id @param {string} sought @param {(files: { files: Record<string, unknown> }) => Promise<unknown>} answer */
  const hear = async (id, sought, answer) => {
    // The server tells of a question until its answer is there.
    if (!machine.answers || answered.has(id)) {
      return;
    }
    answered.add(id);
    machine.asked.push(sought);
    const fit = machine.names.filter((name) => name.toLowerCase().includes(sought.toLowerCase()));
    await answer({ files: { names: fit.slice(0, machine.most), whole: fit.length <= machine.most } });
  };
  const look = async () => {
    const { asks, setupAsks } = await hearAll(baseUrl, token, checkout, as, { repository, names_files: true });
    for (const { id, run, want, sought = '' } of asks) {
      if (want === 'files') {
        await hear(id, sought, (files) => answerAsk(baseUrl, token, run, id, files));
      }
    }
    for (const ask of setupAsks) {
      if (ask.want === 'files') {
        await hear(ask.id, ask.sought ?? '', (files) => answerSetupAsk(baseUrl, token, checkout, ask.id, files));
      }
    }
  };
  const stop = await keepsAsking(look);
  return machine;
}
