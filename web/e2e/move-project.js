// @ts-check
/**
 * A project made to look as if it moved to another server, for a case that needs one that can only be
 * read: moving one for real takes its export. The server reads the project from the database on each
 * request, so the change shows on the next page it renders.
 */

import { DatabaseSync } from 'node:sqlite';

/** How long a write may wait for the server's own transactions, in milliseconds. */
const BUSY_TIMEOUT_MS = 5000;

/** @param {string} database the server's database file @returns {void} */
export function moveProjects(database) {
  const db = new DatabaseSync(database, { timeout: BUSY_TIMEOUT_MS });
  try {
    db.prepare('UPDATE projects SET moved_at = ?, moved_to = ?').run(BigInt(Date.now()) * 1_000_000n, 'https://new.example.com');
  } finally {
    db.close();
  }
}
