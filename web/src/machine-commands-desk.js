// @ts-check
/** Where a person reads and changes the commands of their machines, with the code of each. */

import { machineCodes } from './machine-codes.js';
import { asksNothing, formOf, placeOf, stopOf, wantedOf } from './machine-commands-form.js';
import { fileSays, movedTo } from './machine-commands-moved.js';
import { faultSaid } from './machine-commands-words.js';
import { parseCommandsAnswer } from './machine-commands.js';
import { sealedDesk } from './machine-sealed-desk.js';

/** @typedef {import('./machine-commands.js').Refusal} Refusal */
/** @typedef {import('./machine-commands-form.js').CommandsForm} CommandsForm */

/** Why there is nothing to show. @typedef {import('./machine-sealed-desk.js').Locked | import('./machine-commands.js').NotShown} Closed */

/** Runs are in the way, or the file is a link or could not be written. @typedef {Extract<Refusal, { is: 'runs_at_work' | 'linked' | 'not_written' }>} InTheWay */

/** @typedef {import('./machine-form-desk.js').Unsaved<Closed, InTheWay>} Unsaved */

/** @typedef {import('./machine-form-desk.js').Card<CommandsForm, Closed, InTheWay>} Card */

/** @type {import('./machine-sealed-desk.js').SealedRules<import('./machine-commands.js').Standing, import('./machine-commands-form.js').TypedParts, Closed, Exclude<Refusal, { is: 'changed' }>, InTheWay>} */
const RULES = Object.freeze({
  formOf,
  wantedOf,
  asksNothing,
  stopOf: (form) => {
    const stop = stopOf(form);
    return stop === null ? null : { place: stop.place, why: faultSaid(stop.part, stop.place, stop.fault) };
  },
  movedTo,
  hasRest: (form) => fileSays(form).size > 0,
  refused: ({ typed }, refusal) => {
    if (refusal.is !== 'field') {
      return refusal;
    }
    const place = placeOf(typed, refusal.place);
    return { is: 'field', place, why: faultSaid(refusal.place.part, place, refusal.why) };
  },
});

/** @typedef {ReturnType<typeof commandsDesk>} CommandsDesk */

/**
 * @template H
 * @param {Omit<import('./machine-sealed-desk.js').SealedDeskDeps<H>, 'codes'> & { codes?: import('./machine-codes.js').MachineCodes }} deps
 *   `codes` are shared with the other forms of the page, or the form has its own
 */
export const commandsDesk = ({ codes = machineCodes(), ...kept }) => sealedDesk({
  ...kept, codes, about: 'commands', parse: parseCommandsAnswer, rules: RULES,
});
