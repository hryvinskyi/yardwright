// @ts-check
/** What the runs of a machine execute, as the machine writes it, for the tests of what the page makes of it. */

import { parseCommandsAnswer } from '../src/machine-commands.js';

/** A named command as the machine writes it. @param {string} name @param {string} command */
export const named = (name, command) => ({ name, command });

/** The commands as they stand. @param {object} [over] */
export const stands = (over = {}) => ({
  prepare: { rows: [] },
  checks: { rows: [named('unit', './check unit'), named('lint', './check lint'), named('types', './check types')] },
  before_push: { rows: [] },
  clean_up: { rows: [] },
  commands: { rows: ['./tool list', './tool show'] },
  variables: { rows: ['EXAMPLE_HOME'] },
  copy: { rows: [] },
  digest: 'a'.repeat(64),
  made: [],
  ...over,
});

/** The commands as they stand, read. @param {object} [over] */
export const standing = (over) => {
  const read = parseCommandsAnswer({ commands: { stands: stands(over) } });
  if (read.kind !== 'stands') {
    throw new Error('the sample is no commands');
  }
  return read.standing;
};
