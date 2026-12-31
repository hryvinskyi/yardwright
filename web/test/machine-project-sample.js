// @ts-check
/** What a machine found of its project, as the machine writes it, for the tests of what the page makes of it. */

import { parseProjectAnswer } from '../src/machine-project.js';

/** A proposal that the project names and the settings do not have. @param {string} row @param {string} command @param {object} [over] */
export const proposed = (row, command, over = {}) => ({
  id: `check:.:npm:${row}`,
  root: '',
  kind: 'npm',
  name: row,
  commands: [{ text: command, program: 'npm', is_here: true }],
  runs: [],
  said_by: [{ file: 'package.json', line: 7 }],
  certainty: 'named',
  in_workflow: false,
  part: 'checks',
  row,
  stands: 'new',
  is_marked: true,
  ...over,
});

/** One whose command the project leaves open. @param {string} row @param {readonly string[]} commands @param {object} [over] */
export const open = (row, commands, over = {}) => proposed(row, '', {
  commands: commands.map((text) => ({ text, program: 'npm', is_here: true })), certainty: 'unclear', is_marked: false, ...over,
});

/** One that the settings run already. @param {string} row @param {string} command @param {object} [over] */
export const there = (row, command, over = {}) => proposed(row, command, { stands: 'there', now: command, is_marked: false, ...over });

/** The project as it stands. @param {object} [over] */
export const stands = (over = {}) => ({
  folder: '/home/alice/widgets',
  files: 42,
  has_settings: false,
  components: [{ root: '', kind: 'npm', name: 'widgets', file: 'package.json', packages: 0, is_known: true }],
  proposals: [proposed('test', 'npm test'), proposed('lint', 'npm run lint')],
  without_room: 0,
  not_named: [],
  questions: [],
  uncovered: [],
  not_read: { files: [], commands: {}, unfit_commands: 0, packages: 0, components: 0, proposals: 0, unnamed_files: 0, repositories: [] },
  base: { named: 'origin/main' },
  not_told: 0,
  digest: 'a'.repeat(64),
  made: [],
  ...over,
});

/** The project as it stands, read. @param {object} [over] */
export const standing = (over) => {
  const read = parseProjectAnswer({ project: { stands: stands(over) } });
  if (read.kind !== 'stands') {
    throw new Error('the sample is no project');
  }
  return read.standing;
};
