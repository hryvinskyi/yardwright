// @ts-check
/** Where a person reads and changes how the runs of their machines work. */

import { askMachine } from './machine-ask.js';
import { formDesk } from './machine-form-desk.js';
import { asksNothing, formOf, placeOf, stopOf, wantedOf } from './machine-setup-form.js';
import { movedTo } from './machine-setup-moved.js';
import { fileSays } from './machine-setup-words.js';

/** @typedef {import('./machine-setup.js').Closed} Closed */
/** @typedef {import('./machine-setup.js').Refusal} Refusal */

/** Runs would not go on, or a file is a link or could not be written. @typedef {Extract<Refusal, { is: 'runs_at_work' | 'linked' | 'not_written' }>} InTheWay */

/** @typedef {import('./machine-form-desk.js').Unsaved<Closed, InTheWay>} Unsaved */

/** @typedef {import('./machine-form-desk.js').Card<import('./machine-setup-form.js').SetupForm, Closed, InTheWay>} Card */

/** What a field of the request begins with, in a refusal of the server. */
const WANTED = 'wanted.';

/** @type {import('./machine-form-desk.js').FormRules<import('./machine-setup.js').Standing, import('./machine-setup-form.js').Typed, Closed, Exclude<Refusal, { is: 'changed' }>, InTheWay>} */
const RULES = Object.freeze({
  formOf,
  wantedOf,
  asksNothing,
  stopOf,
  movedTo,
  // In how many places the file says something else is the same, wherever the page changes what agents are given.
  hasRest: (form) => fileSays(form, true).size > 0,
  refused: ({ typed }, refusal) => (refusal.is === 'field' ? { is: 'field', place: placeOf(typed, refusal.field), why: refusal.why } : refusal),
  misfit: ({ typed }, { details: { field, why } }) => (typeof field === 'string' && field.startsWith(WANTED) && typeof why === 'string'
    ? { place: placeOf(typed, field.slice(WANTED.length)), why }
    : null),
  // The server passes on no look that asks for more than how the file stands.
  givesUp: () => ({}),
  isUnsettled: () => false,
  endsTyped: () => false,
});

/**
 * @template H
 * @typedef {object} SetupDeskDeps
 * @property {import('./kanban-gateway.js').KanbanGateway['send']} send
 * @property {import('./kanban-gateway.js').KanbanGateway['setup']} setup
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => string} newKey a name nobody else gives to a change
 * @property {() => void} onChange
 * @property {() => void} onSaved
 * @property {() => void} onSignedOut
 */

/** @typedef {ReturnType<typeof setupDesk>} SetupDesk */

/**
 * @template H
 * @param {SetupDeskDeps<H>} deps
 */
export const setupDesk = ({ send, setup, timer, ...kept }) => formDesk({
  ...kept,
  rules: RULES,
  ask: (listener, body, signal) => askMachine({
    make: () => send({ method: 'POST', path: `/run-listeners/${listener}/asks`, body }),
    read: (number) => setup(listener, number, signal),
    timer,
    // The machine may be at the change by now, whoever sees the page.
    leaves: () => false,
  }, signal),
});
