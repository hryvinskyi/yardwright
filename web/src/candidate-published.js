// @ts-check
/**
 * Which of the candidates on a person's machines were published, for those whose proposal the page does not show: its
 * list holds the last ones that closed, and a machine keeps a candidate for longer. The server is asked about each
 * once, until the page is seen again.
 */

import { list, record, text } from './shape.js';

/**
 * @param {unknown} body
 * @returns {readonly string[]}
 * @throws {import('./shape.js').ContractError}
 */
export const parsePublished = (body) => list(text)(record(body, 'answer').published, 'published');

/** @param {(candidates: readonly string[]) => Promise<import('./server-door.js').ReadOutcome<readonly string[]>>} ask which of these candidates were published */
export function publishedOnes(ask) {
  /** @type {Set<string>} */
  const published = new Set();
  /** @type {Set<string>} */
  const asked = new Set();
  return {
    /** Those that are known to be published. */
    all: () => [...published],

    /** Learns it of `candidates`. Without an answer they count as not published, and are asked about again. @param {readonly string[]} candidates */
    async learn(candidates) {
      const unknown = candidates.filter((one) => !asked.has(one) && !published.has(one));
      if (unknown.length === 0) {
        return;
      }
      const answer = await ask(unknown);
      if (answer.kind === 'ok') {
        unknown.forEach((one) => asked.add(one));
        answer.value.forEach((one) => published.add(one));
      }
    },

    /** Has those that were not published be asked about anew. */
    forget: () => asked.clear(),
  };
}
