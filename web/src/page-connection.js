// @ts-check
/**
 * The page's one connection to the server, put together: its question is the check of the session, which
 * the server answers whoever asks, and the browser tells when it went offline and came back. Everything the
 * page asks the server for goes through `fetch` here, so that each answer counts and is in the language of the page.
 */

import { connection } from './connection.js';
import { heardFetch, isFromServer } from './heard-fetch.js';
import { askingIn } from './page-language.js';
import { PAGE_TIMER } from './page-timer.js';

/** How long the server may take to answer the page's question, in milliseconds. */
const QUESTION_MS = 5000;

/** @typedef {import('./connection.js').Standing} Standing */

/**
 * @typedef {object} PageConnection
 * @property {typeof fetch} fetch
 * @property {() => Standing} standing
 * @property {() => boolean} isLost whether nothing the page sends would arrive
 * @property {(told: (standing: Standing) => void) => () => void} subscribe
 * @property {(reread: () => Promise<unknown>) => PagePart} part `reread` reads again what a part of the page
 *   shows, once the server is back or the person asks for it
 * @property {() => void} again reads the page again, as the person asks
 * @property {StreamLink} stream
 * @property {() => void} over
 */

/**
 * A part of the page that is read by itself. `read` tells whether what it shows could be read when it was
 * read last: the page stands still while one of its parts could not be.
 * @typedef {{ read: (isRead: boolean) => void, leave: () => void }} PagePart
 */

/**
 * What the page's stream tells of itself. `onReopen` hands over how to open it anew.
 * @typedef {Pick<import('./connection.js').Connection, 'opening' | 'hears' | 'broke' | 'rests'>
 *   & { fetch: typeof fetch, onReopen: (reopen: () => void) => void }} StreamLink
 */

/**
 * @param {Window & typeof globalThis} window
 * @param {string} sessionUrl
 * @returns {PageConnection}
 */
export function pageConnection(window, sessionUrl) {
  /** @type {Set<(standing: Standing) => void>} */
  const watchers = new Set();
  /** How each part of the page is read again. @type {Set<() => Promise<unknown>>} */
  const parts = new Set();
  /** The parts that could not be read. @type {Set<() => Promise<unknown>>} */
  const unread = new Set();
  let reopen = () => {};

  const link = connection({
    ask: async () => isFromServer(await window.fetch(sessionUrl, {
      credentials: 'same-origin',
      redirect: 'error',
      cache: 'no-store',
      signal: AbortSignal.timeout(QUESTION_MS),
    })),
    now: () => new Date(),
    timer: PAGE_TIMER,
    random: Math.random,
    onReopen: () => reopen(),
    onReread: () => Promise.all([...parts].map((read) => read())),
    onChange: (standing) => watchers.forEach((told) => told(standing)),
  });
  const isLost = () => link.standing().link === 'lost';
  const fetch = heardFetch(askingIn((input, init) => window.fetch(input, init), window.document.documentElement.lang), link);

  window.addEventListener('offline', link.unanswered);
  window.addEventListener('online', () => {
    if (isLost()) {
      link.again();
    }
  });

  return {
    fetch,
    standing: link.standing,
    isLost,
    subscribe: (told) => {
      watchers.add(told);
      return () => {
        watchers.delete(told);
      };
    },
    part: (reread) => {
      parts.add(reread);
      return {
        read: (isRead) => {
          if (isRead) {
            unread.delete(reread);
          } else {
            unread.add(reread);
          }
          link.read(unread.size === 0);
        },
        leave: () => {
          parts.delete(reread);
          unread.delete(reread);
        },
      };
    },
    again: link.again,
    stream: {
      opening: link.opening,
      hears: link.hears,
      broke: link.broke,
      rests: link.rests,
      fetch,
      onReopen: (anew) => {
        reopen = anew;
      },
    },
    over: link.over,
  };
}
