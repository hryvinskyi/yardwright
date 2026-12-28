// @ts-check
/**
 * Asking the server for what the palette searches: once the typing pauses, and only the newest query,
 * whose answer alone is told.
 */

import { offerFor } from './palette-offer.js';

/** How long the typing must pause before the server is asked, in milliseconds. */
const TYPING_PAUSE_MS = 200;

/** The region of the search's page that holds what it found. */
const RESULTS = Object.freeze(['results']);

/**
 * The address of the palette's answer for a query.
 * @param {string} query
 * @returns {string}
 */
const answerAddress = (query) => `/ui/search?q=${encodeURIComponent(query)}&palette=1`;

/**
 * @param {import('./region-answer.js').FetchRegions} fetchRegions
 * @param {(offer: import('./palette-offer.js').Offer) => void} onOffer told what to do with the answer to
 *   the newest query
 */
export function createPaletteSearch(fetchRegions, onOffer) {
  /** The newest query: it waits for the typing to pause, or is being asked. @type {AbortController | null} */
  let newest = null;

  const halt = () => {
    newest?.abort();
    newest = null;
  };

  /**
   * @param {string} query
   * @param {AbortSignal} signal
   * @returns {Promise<import('./region-answer.js').RegionsAnswer>}
   */
  const answerOf = async (query, signal) => {
    try {
      return await fetchRegions(answerAddress(query), RESULTS, { signal });
    } catch (error) {
      if (!signal.aborted) {
        console.error('yw: the search could not be read', error);
      }
      return { kind: 'failed' };
    }
  };

  /** @param {string} query @param {AbortSignal} signal */
  const tellAnswer = async (query, signal) => {
    const answer = await answerOf(query, signal);
    if (!signal.aborted) {
      newest = null;
      onOffer(offerFor(answer));
    }
  };

  return {
    /** Stops the wait and the request on its way. */
    halt,

    /** Whether the newest query has no answer yet. */
    isAsking: () => newest !== null,

    /** Asks for `query` once the typing pauses, in place of the one before it. @param {string} query */
    ask(query) {
      halt();
      const mine = new AbortController();
      const { signal } = mine;
      newest = mine;
      const pause = setTimeout(() => {
        tellAnswer(query, signal).catch((error) => console.error('yw: the search failed', error));
      }, TYPING_PAUSE_MS);
      signal.addEventListener('abort', () => clearTimeout(pause), { once: true });
    },
  };
}
