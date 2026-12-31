// @ts-check
/**
 * A browser's session that ends while its page is open, as one does whose time is over: the server knows it
 * no more, and the browser still sends its cookie. Taking the cookie away ends nothing: the server's answer to
 * a request that was on its way brings it back.
 */

import { DatabaseSync } from 'node:sqlite';

/** How long a write may wait for the server's own transactions, in milliseconds. */
const BUSY_TIMEOUT_MS = 5000;

/**
 * Ends the session of every browser that is signed in to the server.
 * @param {string} database the server's database file
 * @returns {void}
 */
export function endSessions(database) {
  const db = new DatabaseSync(database, { timeout: BUSY_TIMEOUT_MS });
  try {
    const ended = db.prepare('DELETE FROM ui_sessions').run();
    if (Number(ended.changes) === 0) {
      throw new Error('no browser is signed in');
    }
  } finally {
    db.close();
  }
}
