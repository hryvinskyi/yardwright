// @ts-check
/** How the runs of a machine work, as the server passes it on, for the tests of what the page makes of it. */

import { parseSetupAnswer } from '../src/machine-setup.js';

export const LISTENER = 'a11ce000a11ce000a11ce000a11ce000';

/** What the page reads of an agent that the machine tells no more of than its words. */
export const NOTHING_MORE = Object.freeze({ isTimed: false, hasVariables: false, hasServers: false });

/** An agent as the machine tells it. @param {object} [over] */
export const agent = (over = {}) => ({ program: 'any', model: null, effort: null, is_timed: false, ...over });

/** What the file of the machine says. @param {object} [over] */
export const setup = (over = {}) => ({
  implementer: agent({ program: { named: 'alpha' }, model: 'alpha-large', effort: 'high' }),
  reviewer: agent(),
  profiles: {
    careful: { implementer: null, reviewer: agent({ program: { named: 'beta' }, effort: 'high', is_timed: true }) },
    other: { implementer: agent({ program: 'unknown', model: 'gamma-1' }), reviewer: null },
  },
  pipeline: 'feature',
  base: { remote: { remote: 'origin', branch: 'main' } },
  branch_prefix: null,
  pull_request: { describe: true, draft: false, template: 'none', own_template: 'absent' },
  ...over,
});

/** @param {object} [over] what the file says otherwise @param {object} [beside] */
export const stands = (over = {}, beside = {}) => ({
  setup: setup(over),
  digest: 'a'.repeat(64),
  programs: [
    { id: 'alpha', name: 'Alpha', efforts: ['low', 'high', 'most'], models: ['example-model', 'example-quick'], is_explicit: false },
    { id: 'beta', name: 'Beta', efforts: ['low', 'high'], is_explicit: false },
    { id: 'delta', name: 'Delta', efforts: ['low'], is_explicit: true },
  ],
  pipelines: { quick: { fit: 'No review' }, feature: { fit: 'Feature' }, broken: 'unfit' },
  described: ['r-0123456789ab'],
  made: [],
  ...beside,
});

/** @param {unknown} answer */
export const parsed = (answer) => {
  const read = parseSetupAnswer({ answer });
  if (read === null) {
    throw new Error('the sample is no answer');
  }
  return read;
};

/** The setup as it stands, read. @param {object} [over] @param {object} [beside] */
export const standing = (over, beside) => {
  const read = parsed({ stands: stands(over, beside) });
  if (read.kind !== 'stands') {
    throw new Error('the sample is no setup');
  }
  return read.standing;
};
