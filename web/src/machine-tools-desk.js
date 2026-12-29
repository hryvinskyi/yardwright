// @ts-check
/** Where a person reads and changes what the agents of their machines are given, with the code of each. */

import { machineCodes } from './machine-codes.js';
import { sealedDesk } from './machine-sealed-desk.js';
import { stopOf } from './machine-tools-bounds.js';
import { asksNothing, formOf, placeOf, wantedOf } from './machine-tools-form.js';
import { fileSays, movedTo } from './machine-tools-moved.js';
import { faultSaid } from './machine-tools-words.js';
import { parseToolsAnswer } from './machine-tools.js';

/** @typedef {import('./machine-tools.js').Refusal} Refusal */
/** @typedef {import('./machine-tools-form.js').ToolsForm} ToolsForm */

/** Why there is nothing to show. @typedef {import('./machine-sealed-desk.js').Locked | import('./machine-tools.js').NotShown} Closed */

/** Runs are in the way, or the file is a link or could not be written. @typedef {Extract<Refusal, { is: 'runs_at_work' | 'linked' | 'not_written' }>} InTheWay */

/** @typedef {import('./machine-form-desk.js').Card<ToolsForm, Closed, InTheWay>} Card */

/** What cannot be so, where it stands in the form. @param {ToolsForm} form @param {{ place: import('./machine-tools.js').Place, why: import('./machine-tools.js').Fault }} stop */
const inForm = (form, { place, why }) => ({ place: placeOf(form, place), why: faultSaid(place, why) });

/** @type {import('./machine-sealed-desk.js').SealedRules<import('./machine-tools.js').Standing, import('./machine-tools-form.js').TypedTools, Closed, Exclude<Refusal, { is: 'changed' }>, InTheWay>} */
const RULES = Object.freeze({
  formOf,
  wantedOf,
  asksNothing,
  stopOf: (form) => {
    const stop = stopOf(wantedOf(form));
    return stop === null ? null : inForm(form, stop);
  },
  movedTo,
  hasRest: (form) => fileSays(form).size > 0,
  refused: (form, refusal) => (refusal.is === 'field' ? { is: 'field', ...inForm(form, refusal) } : refusal),
});

/** @typedef {ReturnType<typeof toolsDesk>} ToolsDesk */

/**
 * @template H
 * @param {Omit<import('./machine-sealed-desk.js').SealedDeskDeps<H>, 'codes'> & { codes?: import('./machine-codes.js').MachineCodes }} deps
 *   `codes` are shared with the other forms of the page, or the form has its own
 */
export const toolsDesk = ({ codes = machineCodes(), ...kept }) => sealedDesk({
  ...kept, codes, about: 'tools', parse: parseToolsAnswer, rules: RULES,
});
