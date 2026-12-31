// @ts-check
/**
 * The form that makes the pool of worktrees of a machine, or changes it: what a person typed into it, beside
 * what the file of the machine says. Pure, so that what is asked of the machine is proven without a page.
 *
 * A field in which nothing is typed is a key that is not to be in the file: what holds by default then is
 * named beside it, and never typed for the person.
 */

import { NOTHING, NOT_SHOWN, NO_POOL } from './machine-form-words.js';
import { FIELDS, TEXT_FIELDS, ofTexts } from './machine-pool.js';

/** @typedef {import('./machine-pool.js').Field} Field */
/** @typedef {import('./machine-pool.js').TextField} TextField */
/** @typedef {import('./machine-pool.js').Standing} Standing */
/** @typedef {import('./machine-pool.js').Fault} Fault */

/** What a person typed into each field; `null` for one that only the file changes. @typedef {import('./machine-pool.js').Texts & { readonly count: string }} Typed */

/**
 * A form: how the pool stood when it was last read, and what is typed. `hasMoved`: it changed after the
 * person began, so they look their words over beside what the file says now.
 * @typedef {{ standing: Standing, typed: Typed, hasMoved: boolean }} PoolForm
 */

/** The most worktrees of a pool. The machine judges every change again; here its bounds are said before one is sent. */
export const MOST = 32;

/** The longest text of a field, in bytes. */
export const BYTES = 1000;

/** The longest name of a worktree, in characters. */
export const NAME_CHARS = 64;

/** Whether a field is a command, which can have lines. @param {Field} field */
export const isCommand = (field) => field === 'prepare' || field === 'reset' || field === 'idle';

/** Whether there is no pool unless something is typed there. @param {Field} field @param {Standing} standing */
export const isRequired = (field, { defaults }) => field === 'count' || field === 'prepare' || field === 'reset' || (field === 'root' && defaults.root === null);

/** What a form says that nothing was typed into. @param {Standing} standing @returns {Typed} */
const untouched = ({ fields }) => (fields === null ? { count: '', ...ofTexts(() => '') } : { ...fields, count: String(fields.count) });

/** @param {Standing} standing @returns {PoolForm} */
export const formOf = (standing) => ({ standing, typed: untouched(standing), hasMoved: false });

/** What was typed with another text in a field. @param {Typed} typed @param {Field} field @param {string} text @returns {Typed} */
export const withText = (typed, field, text) => ({ ...typed, [field]: text });

/** @param {string} text */
const isBlank = (text) => /^\p{White_Space}*$/u.test(text);

/**
 * What is asked for in a text, `null` for nothing. The blank space around a line that was typed is left out,
 * as the machine would take it for a part of the name; that of a command is its own.
 * @param {PoolForm} form
 * @param {TextField} field
 */
const textAsked = ({ standing, typed }, field) => {
  const [text, set] = [typed[field], untouched(standing)[field]];
  if (text === null || set === null || isBlank(text)) {
    return null;
  }
  return isCommand(field) || text === set ? text : text.trim();
};

/** What is asked of the machine, as the request writes it: every field. @param {PoolForm} form */
export const wantedOf = (form) => ({ count: Number(form.typed.count), ...ofTexts((field) => textAsked(form, field)) });

/** Whether a form asks for nothing. Where there is no pool it asks for one, whatever is typed. @param {PoolForm} form */
export const asksNothing = (form) => form.standing.fields !== null && JSON.stringify(wantedOf(form)) === JSON.stringify(wantedOf(formOf(form.standing)));

/** Whether a prefix makes names of so many worktrees. @param {string} prefix @param {number} count */
const makesNames = (prefix, count) => /^[a-z0-9][a-z0-9._-]*$/.test(prefix) && `${prefix}${count}`.length <= NAME_CHARS;

/**
 * The rules of the fields that have one besides their bounds. Where a folder can lie the machine alone tells.
 * @type {Readonly<Partial<Record<TextField, { isKept: (text: string, count: number) => boolean, fault: Fault }>>>}
 */
const RULES = Object.freeze({
  idle_after: { isKept: (text) => /^(?:[0-9]+[dhms])+$/.test(text) && /[1-9]/.test(text), fault: 'no_duration' },
  prefix: { isKept: makesNames, fault: 'no_names' },
  base: { isKept: (text) => !text.startsWith('-') && !/\p{White_Space}/u.test(text), fault: 'no_ref' },
});

/** What a text breaks. @param {PoolForm} form @param {TextField} field @returns {Fault | null} */
const faultIn = (form, field) => {
  const text = textAsked(form, field);
  if (text === null) {
    return isRequired(field, form.standing) && untouched(form.standing)[field] !== null ? 'empty' : null;
  }
  if (new TextEncoder().encode(text).length > BYTES) {
    return 'long';
  }
  if ((isCommand(field) ? /[^\P{Cc}\n]/u : /\p{Cc}/u).test(text)) {
    return 'character';
  }
  const rule = RULES[field];
  return rule === undefined || rule.isKept(text, Number(form.typed.count)) ? null : rule.fault;
};

/** @param {string} typed @returns {Fault | null} */
const faultOfCount = (typed) => {
  if (isBlank(typed)) {
    return 'empty';
  }
  return /^[0-9]+$/.test(typed.trim()) && Number(typed) >= 1 && Number(typed) <= MOST ? null : 'range';
};

/** The first thing that cannot be so, from the top. @param {PoolForm} form @returns {{ place: Field, fault: Fault } | null} */
export const stopOf = (form) => {
  for (const place of FIELDS) {
    const fault = place === 'count' ? faultOfCount(form.typed.count) : faultIn(form, place);
    if (fault !== null) {
      return { place, fault };
    }
  }
  return null;
};

/**
 * What a person typed when the pool changed after they began: their words in each field they typed into,
 * and the file's own in every other. What they typed into a field that only the file changes now stands,
 * and is asked for no more.
 * @param {PoolForm} form
 * @param {Standing} standing how the pool stands now
 * @returns {PoolForm}
 */
export const movedTo = ({ standing: before, typed }, standing) => {
  const [was, now] = [untouched(before), untouched(standing)];
  return {
    standing,
    hasMoved: true,
    typed: {
      count: typed.count === was.count ? now.count : typed.count,
      ...ofTexts((field) => (typed[field] === was[field] ? now[field] : typed[field])),
    },
  };
};

/**
 * What the file says now in each field where something else is typed; nothing while it is the one the person
 * began with.
 * @param {PoolForm} form
 * @returns {ReadonlyMap<string, string>}
 */
export const fileSays = (form) => {
  if (!form.hasMoved) {
    return new Map();
  }
  const { standing, typed } = form;
  const its = untouched(standing);
  const texts = TEXT_FIELDS.filter((field) => (its[field] === null ? typed[field] !== null : textAsked(form, field) !== (isBlank(its[field]) ? null : its[field])));
  return new Map([
    ...(typed.count.trim() === its.count ? [] : [/** @type {const} */ (['count', its.count === '' ? NO_POOL : its.count])]),
    ...texts.map((field) => /** @type {const} */ ([field, its[field] === null ? NOT_SHOWN : its[field] || NOTHING])),
  ]);
};
