// @ts-check
/**
 * What a form of the board was filled with: its fields by name, what a person changed in an edit, and
 * what they picked. Pure, so a test reads a form without a page.
 */

/** @typedef {import('./kanban-requests.js').Ask} Ask */

/** The names and values of a form's fields. @typedef {readonly (readonly [string, string])[]} Entries */

/**
 * What a form was filled with.
 * @typedef {object} Filled
 * @property {(name: string) => string} text the value of a field, trimmed; `''` without one
 * @property {(name: string) => readonly string[]} all every value given under a name
 */

/**
 * @param {Entries} entries
 * @returns {Filled}
 */
export function filledWith(entries) {
  const all = (/** @type {string} */ name) => entries.flatMap(([field, value]) => (field === name ? [value.trim()] : []));
  return { all, text: (name) => all(name)[0] ?? '' };
}

/**
 * What a form was filled with, and more beside it.
 * @param {Filled} filled
 * @param {Entries} entries
 * @returns {Filled}
 */
export function alsoFilledWith(filled, entries) {
  const more = filledWith(entries);
  const all = (/** @type {string} */ name) => [...filled.all(name), ...more.all(name)];
  return { all, text: (name) => all(name)[0] ?? '' };
}

/**
 * The fields of an item as its form holds them, by name; an optional one that is not set is `''`.
 * @param {import('./kanban-item.js').Fields} fields
 * @returns {Readonly<Record<string, string>>}
 */
export const formValues = (fields) => ({
  title: fields.title,
  summary: fields.summary,
  priority: String(fields.priority),
  severity: fields.severity ?? '',
  module: fields.module ?? '',
  environment: fields.environment ?? '',
  work_type: fields.workType ?? '',
});

/**
 * What a person changed in an edit's form, and their reason: the entries that differ from the fields
 * the form was opened with. Whatever somebody else changes in the other fields stands, whether the
 * form is sent now or closed and opened again.
 * @param {Entries} entries
 * @param {import('./kanban-item.js').Fields} fields
 * @returns {Entries}
 */
export function touched(entries, fields) {
  const before = formValues(fields);
  return entries.filter(([name, value]) => value.trim() !== (before[name] ?? '').trim());
}

/**
 * A place in the queue as it was picked: the one after the last item is `end`, whichever item is last
 * by then.
 * @param {string} place as a form names it
 * @returns {string}
 */
export const placePicked = (place) => (place.startsWith('after:') ? 'end' : place);

/**
 * A link as it is picked to be taken back.
 * @param {{ from: number | string, to: number | string, kind: string }} link
 * @returns {string}
 */
export const linkPicked = ({ from, to, kind }) => `${from} ${to} ${kind}`;

/**
 * A session of a run as it is picked to be named.
 * @param {string} run
 * @param {number | string} session its number
 * @returns {string}
 */
export const sessionPicked = (run, session) => `${run} ${session}`;

/**
 * A place that a run goes back to as it is picked.
 * @param {string} run
 * @param {string} place as `placeNamed` names it
 * @returns {string}
 */
export const placeOfRunPicked = (run, place) => `${run} ${place}`;

/**
 * What was picked for a request to go back, apart: the run, and the name of the place.
 * @param {string} pick
 * @returns {{ run: string, place: string }}
 */
export function placeOfRunIn(pick) {
  const [run = '', ...place] = pick.split(' ');
  return { run, place: place.join(' ') };
}

/**
 * What a filled form picked of what its request can be asked for with, for those that can.
 * @type {Readonly<Partial<Record<Ask, (filled: Filled) => string>>>}
 */
const PICKED = Object.freeze({
  new: (filled) => filled.text('pick'),
  apart: (filled) => filled.text('parent'),
  'wait-no-more': (filled) => filled.text('item'),
  'drop-pr': (filled) => filled.text('pr'),
  write: (filled) => filled.text('to'),
  'delete-note': (filled) => filled.text('note'),
  'remove-file': (filled) => filled.text('file'),
  unlink: (filled) => linkPicked({ from: filled.text('from'), to: filled.text('to'), kind: filled.text('kind') }),
  lift: (filled) => filled.text('hold'),
  reorder: (filled) => placePicked(filled.text('place')),
  stop: (filled) => filled.text('run'),
  resume: (filled) => filled.text('run'),
  'bring-in-base': (filled) => filled.text('run'),
  publish: (filled) => filled.text('run'),
  retarget: (filled) => filled.text('run'),
  'go-on-from': (filled) => filled.text('run'),
  'ask-review': (filled) => filled.text('run'),
  'go-back': (filled) => placeOfRunPicked(filled.text('run'), filled.text('to')),
  'name-run': (filled) => filled.text('run'),
  'name-session': (filled) => sessionPicked(filled.text('run'), filled.text('session')),
});

/**
 * What a filled form picked: which hold to lift, the place in the queue, or the run; `''` in any other form.
 * @param {Ask} ask
 * @param {Filled} filled
 * @returns {string}
 */
export const pickedIn = (ask, filled) => PICKED[ask]?.(filled) ?? '';
