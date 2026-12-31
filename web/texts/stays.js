// @ts-check
/** The texts of the scripts that are the same in every language of the pages. */

/** Names of keys, of programs, of a language and of what a browser or a protocol calls something. */
const NAMES = new Set([
  'Alt', 'Arrow', 'Control', 'Ctrl', 'Enter', 'Escape', 'Meta', 'Shift', 'Tab',
  'Cursor', 'Windsurf', 'Zed', 'English', 'Authorization', 'Files',
]);

/** What no person reads: keys of rows, and what the console tells of a fault of the page. */
const UNSEEN = {
  'agents-office.js': ['${key} reviewer'],
  'kanban-together.js': ['no action is named '],
  'latest-read.js': ['yw: ${what} could not be read'],
  'own-screens.js': ['yw: ${what} could not be drawn'],
  'view-config.js': ['a value holding ', 'a whole number from '],
};

/** What is written to an agent. */
const TO_AGENT = {
  'kanban-findings.js': ['… ${leftOut} bytes left out …'],
  'kanban-line-places.js': ['${number} as the reviewer saw it, '],
  'kanban-remarks.js': ['What changed', 'Why', 'How it looks', 'The story of your change, ', 'The picture “${view}” ', 'Remarks on what you changed'],
  'kanban-review-request.js': ['Look at the whole pull request.', 'Look for mistakes, missed cases and missing tests.'],
  'kanban-reviewers.js': ['${one.author ?? "somebody whose account is gone"} wrote in the review: '],
};

/** What the history of an item keeps, for readers of every language. */
const KEPT = {
  'kanban-requests.js': ['Added the label ', 'Took the label '],
  'kanban-subtasks-view.js': ['Put ${way === "earlier" ? "before" : "after"} '],
};

/** What another member reads, whose pages may be in another language. */
const TO_MEMBERS = {
  'kanban-write-form.js': ['About an item'],
};

/** What is written to the authors of yw. */
const TO_AUTHORS = {
  'problem-report.js': ['What I did:', 'What I expected:', 'What happened:', 'Server: yw ', 'Browser: '],
};

/** What is said in the language that it tells of. */
const IN_ITS_OWN = {
  'settings-language.js': ['The pages you open from now on are in English.', 'Show this page in English too'],
};

/** By script, how each of these texts begins. @type {Readonly<Record<string, readonly string[]>>} */
const STAYS = { ...UNSEEN, ...TO_AGENT, ...KEPT, ...TO_MEMBERS, ...TO_AUTHORS, ...IN_ITS_OWN };

/**
 * What is wrong with the texts of a script that are not translated: one that should be, and one named here that
 * the script does not have.
 * @param {string} script its name
 * @param {readonly string[]} outside
 * @returns {string[]}
 */
export function untranslatedIn(script, outside) {
  const staying = STAYS[script] ?? [];
  return [
    ...outside.filter((text) => !NAMES.has(text) && !staying.some((begins) => text.startsWith(begins)))
      .map((text) => `not translated: ${text}`),
    ...staying.filter((begins) => !outside.some((text) => text.startsWith(begins)))
      .map((begins) => `said to stay as it is, and not in it: ${begins}`),
  ];
}
