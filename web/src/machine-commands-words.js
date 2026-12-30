// @ts-check
/** What the form of the commands of a machine calls things, and how it says that something cannot be so. Pure. */

import { BOUNDS, NAME_CHARS } from './machine-commands-form.js';
import { IN_FILE, ORIGIN_UNKNOWN } from './machine-form-words.js';
import { tr } from './translate.js';

/** @typedef {import('./machine-commands.js').Part} Part */
/** @typedef {import('./machine-commands.js').Fault} Fault */

/**
 * A part in the words of a person: its title, what it is, what a text of it is called, and what adds a row.
 * @type {Readonly<Record<Part, { title: string, says: string, text: string, add: string }>>}
 */
export const WORDS = Object.freeze({
  prepare: { title: tr('Before the work'), says: tr('Run in the tree of a run before an agent works there, from the top.'), text: tr('Command'), add: tr('Add a command') },
  checks: { title: tr('Checks'), says: tr('What the work has to pass, from the top. At least one.'), text: tr('Command'), add: tr('Add a check') },
  before_push: { title: tr('Before the push'), says: tr('Run each time before the branch of a run is pushed.'), text: tr('Command'), add: tr('Add a command') },
  clean_up: { title: tr('After the work'), says: tr('Run each time a run lets go of its tree.'), text: tr('Command'), add: tr('Add a command') },
  commands: { title: tr('Commands an agent may run'), says: tr('What the agent that does the work may run besides the checks.'), text: tr('Command'), add: tr('Add a command') },
  variables: { title: tr('Variables passed on'), says: tr('Names of variables that all these commands get from the terminal the run works in. Write no values here.'), text: tr('Variable'), add: tr('Add a variable') },
  copy: { title: tr('Files copied into a run’s tree'), says: tr('Paths from the top of the checkout to files that git does not keep.'), text: tr('Path'), add: tr('Add a path') },
});

/** What a text of a part has to be. @type {Readonly<Record<Part, { empty: string, character: string }>>} */
const TEXTS = Object.freeze({
  prepare: { empty: tr('Write a command, or remove the row.'), character: tr('Besides new lines, a command has no control characters, such as a tab.') },
  checks: { empty: tr('Write a command, or remove the row.'), character: tr('Besides new lines, a command has no control characters, such as a tab.') },
  before_push: { empty: tr('Write a command, or remove the row.'), character: tr('Besides new lines, a command has no control characters, such as a tab.') },
  clean_up: { empty: tr('Write a command, or remove the row.'), character: tr('Besides new lines, a command has no control characters, such as a tab.') },
  commands: { empty: tr('Write a command, or remove the row.'), character: tr('A command here is one line, without control characters.') },
  variables: { empty: tr('Write the name of a variable, or remove the row.'), character: tr('A name has only the letters A to Z, digits and _, and begins with no digit.') },
  copy: { empty: tr('Write a path, or remove the row.'), character: tr('A path has no \\, no : and no character that is not shown.') },
});

/** What is said at a name. @type {Readonly<Partial<Record<Fault, string>>>} */
const OF_NAME = Object.freeze({
  empty: tr('Name the command, or remove the row.'),
  long: tr('A name has at most {most} characters.', { most: NAME_CHARS }),
  character: tr('A name is one line, without control characters.'),
  twice: tr('Another row of this list has the same name.'),
  was: ORIGIN_UNKNOWN,
});

/** What is said at the text of a row. @param {Part} part @returns {Readonly<Partial<Record<Fault, string>>>} */
const ofText = (part) => ({
  empty: TEXTS[part].empty,
  long: tr('This is longer than {bytes} bytes.', { bytes: BOUNDS[part].bytes }),
  character: TEXTS[part].character,
  twice: tr('Another row of this list says the same.'),
  was: ORIGIN_UNKNOWN,
  path_empty: TEXTS[part].empty,
  path_long: tr('This is longer than {bytes} bytes.', { bytes: BOUNDS[part].bytes }),
  path_absolute: tr('A path goes from the top of the checkout, so it does not begin with /.'),
  path_character: TEXTS[part].character,
  path_part: tr('A path has no . or .. between its /, and no / at its end or beside another.'),
  path_gits_own: tr('Git keeps its own files there, and those are not copied.'),
});

/** What is said of a part as a whole. @param {Part} part @returns {Readonly<Partial<Record<Fault, string>>>} */
const ofPart = (part) => ({
  many: fullSaid(part),
  none_left: tr('A run needs one check at least.'),
  in_file: IN_FILE,
});

/** What is said of a part that takes no more rows. @param {Part} part */
export const fullSaid = (part) => tr('This list has at most {most} rows.', { most: BOUNDS[part].most });

/**
 * Why something cannot be so, at the place where it stands in the form.
 * @param {Part} part
 * @param {string} place
 * @param {Fault} fault
 */
export const faultSaid = (part, place, fault) => {
  const said = place === part ? ofPart(part) : place.endsWith('.name') ? OF_NAME : ofText(part);
  return said[fault] ?? tr('The machine does not take this.');
};
