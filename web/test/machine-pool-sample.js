// @ts-check
/** The pool of worktrees of a machine, as the machine writes it, for the tests of what the page makes of it. */

import { parsePoolAnswer } from '../src/machine-pool.js';

/** What the file of a machine says of its pool. @param {object} [over] */
export const fields = (over = {}) => ({
  count: 3,
  prepare: { is: './scripts/prepare' },
  reset: { is: './scripts/reset' },
  idle: null,
  idle_after: { is: '1h' },
  root: { is: '../pool' },
  prefix: null,
  base: null,
  ...over,
});

/** What holds where a file says nothing. */
export const DEFAULTS = Object.freeze({ root: '/home/alice/widgets-worktrees', prefix: 'worktree', base: 'origin/main', idle_after: '30m' });

/** A pool as it stands. @param {object} [over] */
export const stands = (over = {}) => ({
  says: { fields: fields() },
  defaults: DEFAULTS,
  digest: 'a'.repeat(64),
  made: [],
  worktrees: { ready: 3, preparing: false },
  ...over,
});

/** How it stands where there is no pool. @param {object} [over] */
export const standsWithout = (over = {}) => stands({ says: 'none', worktrees: null, ...over });

/** A pool as it stands, read. @param {object} raw */
export const standing = (raw) => {
  const read = parsePoolAnswer({ pool: { stands: raw } });
  if (read.kind !== 'stands') {
    throw new Error('the sample is no pool');
  }
  return read.standing;
};
