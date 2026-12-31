// @ts-check
/** Where a person looks at the project on one of their machines and takes its commands for the runs, with the code of the machine. */

import { machineCodes } from './machine-codes.js';
import { faultSaid } from './machine-commands-words.js';
import { asked, asksNothing, formOf, placeOf, stopOf, wantedOf } from './machine-project-form.js';
import { movedTo } from './machine-project-moved.js';
import { CHOICE_FAULTS, commandFault } from './machine-project-words.js';
import { parseProjectAnswer } from './machine-project.js';
import { sealedDesk } from './machine-sealed-desk.js';

/** @typedef {import('./machine-project.js').Refusal} Refusal */
/** @typedef {import('./machine-project-form.js').ProjectForm} ProjectForm */

/** Why there is nothing to show. @typedef {import('./machine-sealed-desk.js').Locked | import('./machine-project.js').NotShown} Closed */

/** Runs are in the way, only the person there can write such settings, or the file is a link or could not be written. @typedef {Extract<Refusal, { is: 'runs_at_work' | 'by_hand' | 'linked' | 'not_written' }>} InTheWay */

/** @typedef {import('./machine-form-desk.js').Unsaved<Closed, InTheWay>} Unsaved */

/** @typedef {import('./machine-form-desk.js').Card<ProjectForm, Closed, InTheWay>} Card */

/** What is said at a place that breaks a rule. @param {ProjectForm} form @param {import('./machine-project-form.js').Stop} stop */
const saidAt = (form, { place, part, fault }) => {
  const its = asked(form).find((one) => one.place === place);
  return { place, why: its === undefined ? faultSaid(part, place, fault) : commandFault(its.proposal, place, fault) };
};

/** @type {import('./machine-sealed-desk.js').SealedRules<import('./machine-project.js').Standing, import('./machine-project-form.js').Typed, Closed, Exclude<Refusal, { is: 'changed' }>, InTheWay>} */
const RULES = Object.freeze({
  formOf,
  wantedOf,
  asksNothing,
  stopOf: (form) => {
    const stop = stopOf(form);
    return stop === null ? null : saidAt(form, stop);
  },
  movedTo,
  hasRest: ({ typed }) => typed.aside.some(({ isMet }) => !isMet),
  refused: (form, refusal) => {
    if (refusal.is !== 'choice') {
      return refusal;
    }
    const { fault } = refusal;
    const place = placeOf(form, fault);
    return fault.is === 'row'
      ? { is: 'field', ...saidAt(form, { place, part: fault.place.part, fault: fault.why }) }
      : { is: 'field', place, why: CHOICE_FAULTS[fault.is] };
  },
});

/** @typedef {ReturnType<typeof projectDesk>} ProjectDesk */

/**
 * @template H
 * @param {Omit<import('./machine-sealed-desk.js').SealedDeskDeps<H>, 'codes'> & { codes?: import('./machine-codes.js').MachineCodes }} deps
 *   `codes` are shared with the other forms of the page, or the form has its own
 */
export const projectDesk = ({ codes = machineCodes(), ...kept }) => sealedDesk({
  ...kept, codes, about: 'project', parse: parseProjectAnswer, rules: RULES,
});
