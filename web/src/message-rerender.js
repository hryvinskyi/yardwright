// @ts-check
/**
 * A message appended live is replaced by the form the server renders it in, with the references in
 * it linked and its marks drawn: once the burst of messages settles, the page is asked for once more at the address it
 * is read from (on a page answering a form, the screen's address rather than the one the form
 * posted to), one request at a time, and each message appended live is swapped for the element of
 * the same `id` in the answer. Nothing else is replaced, so a reply being written and the scroll
 * position stay; when the answer fails, lacks the message, or the page's address changed meanwhile,
 * the message stays as appended.
 */

import { answerStillWanted } from './answer-address.js';
import { coalesce } from './coalesce.js';
import { anchorOf } from './message-anchors.js';
import { CONVERSATION_REGION, forPage, renderedMessages } from './message-rendering.js';
import { PAGE_TIMER } from './page-timer.js';
import { settle } from './rendered-messages.js';

/** How long the messages of one burst are gathered before their rendered form is asked for, in milliseconds. */
const BURST_MS = 500;

/**
 * @typedef {object} Rerender
 * @property {(message: number) => void} add a message was appended live and waits for its rendered form
 * @property {() => void} cancel drops the request waiting, if any
 */

/**
 * What the replacement is given.
 * @typedef {object} RerenderDeps
 * @property {HTMLElement} root the conversation
 * @property {AbortSignal} signal ends the replacement with the conversation
 * @property {{ now(): Date }} clock the time the copies' times are written against
 * @property {import('./region-answer.js').FetchRegions} fetchRegions reads the conversation's page again
 * @property {Pick<import('./readable-address.js').PageAddress, 'readable'>} address the address the page is read from
 */

/**
 * Replaces the messages appended live in `root` by their rendered form.
 * @param {RerenderDeps} deps
 * @returns {Rerender}
 */
export function createRerender({ root, signal, clock, fetchRegions, address }) {
  const doc = root.ownerDocument;
  /** The messages appended live that wait for their rendered form. @type {number[]} */
  let waiting = [];
  let running = false;
  let again = false;

  /**
   * Asks for the conversation's page once and swaps each message waiting for its rendered form.
   * @returns {Promise<void>}
   */
  const render = async () => {
    if (waiting.length === 0) {
      return;
    }
    const asked = [...waiting];
    const fetchedFor = address.readable();
    /** @type {Map<number, Element>} */
    let incoming = new Map();
    try {
      const answer = await fetchRegions(fetchedFor, [CONVERSATION_REGION], { signal });
      const region = answer.kind === 'ok' ? answer.regions.get(CONVERSATION_REGION) : undefined;
      if (region !== undefined && answerStillWanted(fetchedFor, address.readable())) {
        incoming = renderedMessages(region);
      }
    } catch (error) {
      if (signal.aborted) {
        return;
      }
      console.error('yw: a message could not be shown in its rendered form', error);
    }
    if (signal.aborted) {
      return;
    }
    const settled = settle(waiting, asked, new Set(incoming.keys()));
    waiting = settled.waiting;
    for (const id of settled.replace) {
      const current = doc.getElementById(anchorOf(id));
      const next = incoming.get(id);
      if (current !== null && next !== undefined && root.contains(current)) {
        current.replaceWith(forPage(doc, next, clock));
      }
    }
  };

  const start = () => {
    if (running) {
      again = true;
      return;
    }
    running = true;
    render()
      .catch((error) => {
        console.error('yw: a message could not be shown in its rendered form', error);
      })
      .finally(() => {
        running = false;
        const more = again && waiting.length > 0 && !signal.aborted;
        again = false;
        if (more) {
          renders.request();
        }
      });
  };

  const renders = coalesce({
    windowMs: BURST_MS,
    timer: PAGE_TIMER,
    run: start,
  });

  return {
    add: (message) => {
      waiting.push(message);
      renders.request();
    },
    cancel: () => renders.cancel(),
  };
}
