// @ts-check
/** What the form of the commands of a machine calls things, and how it says that something cannot be so. Pure. */

import { BOUNDS, NAME_CHARS } from './machine-commands-form.js';

/** @typedef {import('./machine-commands.js').Part} Part */
/** @typedef {import('./machine-commands.js').Fault} Fault */

/**
 * A part in the words of a person: its title, what it is, what a text of it is called, and what adds a row.
 * @type {Readonly<Record<Part, { title: string, says: string, text: string, add: string }>>}
 */
export const WORDS = Object.freeze({
  prepare: { title: 'Before the work', says: 'Run in the tree of a run before an agent works there, from the top.', text: 'Command', add: 'Add a command' },
  checks: { title: 'Checks', says: 'What the work has to pass, from the top. At least one.', text: 'Command', add: 'Add a check' },
  before_push: { title: 'Before the push', says: 'Run each time before the branch of a run is pushed.', text: 'Command', add: 'Add a command' },
  clean_up: { title: 'After the work', says: 'Run each time a run lets go of its tree.', text: 'Command', add: 'Add a command' },
  commands: { title: 'Commands an agent may run', says: 'What the agent that does the work may run besides the checks.', text: 'Command', add: 'Add a command' },
  variables: { title: 'Variables passed on', says: 'Names of variables that all these commands get from the terminal the run works in. Write no values here.', text: 'Variable', add: 'Add a variable' },
  copy: { title: 'Files copied into a run’s tree', says: 'Paths from the top of the checkout to files that git does not keep.', text: 'Path', add: 'Add a path' },
});

/** What is said of a part that only the file shows. */
export const IN_FILE = 'The file sets this in a way that this form does not show. Change it on the machine.';

/** What a text with hidden signs is said to be. */
export const HIDDEN_SIGNS = 'There are signs here that you do not see. This may be something else than it reads.';

/** What a text of a part has to be. @type {Readonly<Record<Part, { empty: string, character: string }>>} */
const TEXTS = Object.freeze({
  prepare: { empty: 'Write a command, or remove the row.', character: 'Besides new lines, a command has no control characters, such as a tab.' },
  checks: { empty: 'Write a command, or remove the row.', character: 'Besides new lines, a command has no control characters, such as a tab.' },
  before_push: { empty: 'Write a command, or remove the row.', character: 'Besides new lines, a command has no control characters, such as a tab.' },
  clean_up: { empty: 'Write a command, or remove the row.', character: 'Besides new lines, a command has no control characters, such as a tab.' },
  commands: { empty: 'Write a command, or remove the row.', character: 'A command here is one line, without control characters.' },
  variables: { empty: 'Write the name of a variable, or remove the row.', character: 'A name has only the letters A to Z, digits and _, and begins with no digit.' },
  copy: { empty: 'Write a path, or remove the row.', character: 'A path has no \\, no : and no character that is not shown.' },
});

/** What is said at a row that is made of none of the file, or of one that another row is made of too. */
const ORIGIN_UNKNOWN = 'The machine does not know which row of its file this was. Remove it and add it again.';

/** What is said at a name. @type {Readonly<Partial<Record<Fault, string>>>} */
const OF_NAME = Object.freeze({
  empty: 'Name the command, or remove the row.',
  long: `A name has at most ${NAME_CHARS} characters.`,
  character: 'A name is one line, without control characters.',
  twice: 'Another row of this list has the same name.',
  was: ORIGIN_UNKNOWN,
});

/** What is said at the text of a row. @param {Part} part @returns {Readonly<Partial<Record<Fault, string>>>} */
const ofText = (part) => ({
  empty: TEXTS[part].empty,
  long: `This is longer than ${BOUNDS[part].bytes} bytes.`,
  character: TEXTS[part].character,
  twice: 'Another row of this list says the same.',
  was: ORIGIN_UNKNOWN,
  path_empty: TEXTS[part].empty,
  path_long: `This is longer than ${BOUNDS[part].bytes} bytes.`,
  path_absolute: 'A path goes from the top of the checkout, so it does not begin with /.',
  path_character: TEXTS[part].character,
  path_part: 'A path has no . or .. between its /, and no / at its end or beside another.',
  path_gits_own: 'Git keeps its own files there, and those are not copied.',
});

/** What is said of a part as a whole. @param {Part} part @returns {Readonly<Partial<Record<Fault, string>>>} */
const ofPart = (part) => ({
  many: fullSaid(part),
  none_left: 'A run needs one check at least.',
  in_file: IN_FILE,
});

/** What is said of a part that takes no more rows. @param {Part} part */
export const fullSaid = (part) => `This list has at most ${BOUNDS[part].most} rows.`;

/**
 * Why something cannot be so, at the place where it stands in the form.
 * @param {Part} part
 * @param {string} place
 * @param {Fault} fault
 */
export const faultSaid = (part, place, fault) => {
  const said = place === part ? ofPart(part) : place.endsWith('.name') ? OF_NAME : ofText(part);
  return said[fault] ?? 'The machine does not take this.';
};
