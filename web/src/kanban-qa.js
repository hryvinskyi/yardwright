// @ts-check
/**
 * What the last check of an item's work came to, as the server words it, and the hold it left for a
 * person. Pure.
 */

import { linkedText, moment, person } from './kanban-references.js';
import { id, nullable, oneOf, record, text } from './shape.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-references.js').Hold} Hold */

/**
 * The outcome of the last check of an item.
 * @typedef {object} Qa
 * @property {import('./kanban-runs.js').Label} label what it came to
 * @property {'current' | 'other_commit' | 'went_back'} standing whether it speaks of the work as it
 *   stands
 * @property {string | null} note why it does not, when it does not
 * @property {string | null} commit the first characters of the commit that was checked
 * @property {import('./kanban-references.js').LinkedText} summary what the check found
 * @property {import('./kanban-references.js').Person} by
 * @property {Date} at
 * @property {number | null} hold the hold it left for a person, while it stands
 */

/** @type {readonly Qa['standing'][]} */
const STANDINGS = ['current', 'other_commit', 'went_back'];

/** @type {readonly ('plain' | 'review' | 'warn' | 'bad')[]} */
const TONES = ['plain', 'review', 'warn', 'bad'];

/** @type {import('./shape.js').Parse<Qa>} */
export const qa = (value, path) => {
  const raw = record(value, path);
  return {
    label: { words: text(raw.words, `${path}.words`), drawn: 'tag', tone: oneOf(TONES)(raw.tone, `${path}.tone`) },
    standing: oneOf(STANDINGS)(raw.standing, `${path}.standing`),
    note: nullable(text)(raw.note, `${path}.note`),
    commit: nullable(text)(raw.commit, `${path}.commit`),
    summary: linkedText(raw.summary, `${path}.summary`),
    by: person(raw.by, `${path}.by`),
    at: moment(raw.at, `${path}.at`),
    hold: nullable(id)(raw.hold, `${path}.hold`),
  };
};

/**
 * The hold the last check of a card's work left for a person, while it stands.
 * @param {Card} card
 * @returns {Hold | null}
 */
export function qaHold({ qa: last, reasons }) {
  const left = reasons.find((reason) => reason.kind === 'hold' && reason.hold.id === last?.hold);
  return left?.kind === 'hold' ? left.hold : null;
}
