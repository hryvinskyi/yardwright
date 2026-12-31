// @ts-check
/**
 * The form that takes what a project proposes into the settings of its runs: what a person ticked and typed,
 * beside what the machine found. Pure, so that what is asked of the machine is proven without a page.
 *
 * A place of the form names a proposal by its part and where it stands in the answer of the machine:
 * `checks.p3.text`. A check that the person adds is named by the key of its row, as in the form of the commands:
 * `checks.r1.name`. A part as a whole goes by its own name.
 */

import { BOUNDS, stopInRows } from './machine-commands-form.js';
import { withLast } from './machine-rows.js';
import { bytesIn, faultOf } from './machine-typed-text.js';

/** @typedef {import('./machine-commands.js').Part} Part */
/** @typedef {import('./machine-commands-form.js').TypedRow} TypedRow */
/** @typedef {import('./machine-project.js').Standing} Standing */
/** @typedef {import('./machine-project.js').Proposal} Proposal */

/**
 * What a person says of a proposal: whether they take it, and the command that it is to run. That is theirs, `isOwn`,
 * once they wrote or picked it; until then it is the one that the project named. `isTouched` tells that they said
 * something of the proposal at all.
 * @typedef {{ isTaken: boolean, text: string, isOwn: boolean, isTouched: boolean }} Choice
 */

/** What a person said of a proposal, what its row ran when they said it, and whether the settings have it so. @typedef {{ proposal: Proposal, choice: Choice, was: string | null, isMet: boolean }} Decision */

/** A row of the settings, and what it runs or is to run. @typedef {{ part: Part, name: string, command: string }} Row */

/** A row that the settings get, or that runs something else in them than what it `was`. @typedef {Row & { was: string | null }} Line */

/**
 * What a person decided: of each proposal that can be taken, by its id; the checks they add; and what they had
 * decided and there is nothing to decide about now, `aside` until it is proposed again.
 * @typedef {{ choices: ReadonlyMap<string, Choice>, checks: readonly TypedRow[], aside: readonly Decision[] }} Typed
 */

/** @typedef {import('./machine-form-desk.js').Form<Standing, Typed>} ProjectForm */

/** The part that holds the checks. @type {'checks'} */
const CHECKS = 'checks';

/** What a proposal runs when nobody types something else; nothing where the project does not say which. @param {Pick<Proposal, 'commands'>} proposal */
export const itsCommand = ({ commands }) => (commands.length === 1 ? commands[0]?.text ?? '' : '');

/** Whether there is something to decide about a proposal: one that the settings run is told of alone. @param {Proposal} proposal */
export const isAsked = ({ stands }) => stands !== 'there';

/** Whether the project leaves open which command it is. @param {Proposal} proposal */
export const isOpen = ({ commands }) => commands.length !== 1;

/** What holds of a proposal while the person says nothing. @param {Proposal} proposal @returns {Choice} */
export const untouched = (proposal) => ({ isTaken: proposal.isMarked, text: itsCommand(proposal), isOwn: false, isTouched: false });

/** The proposals that a person decides about, each with what they say of it and its place. @param {Pick<ProjectForm, 'standing' | 'typed'>} form */
export const asked = ({ standing: { proposals }, typed: { choices } }) => proposals.flatMap((proposal, at) => (isAsked(proposal)
  ? [{ proposal, choice: choices.get(proposal.id) ?? untouched(proposal), place: `${proposal.part}.p${at}.text` }]
  : []));

/** @param {Standing} standing @returns {ProjectForm} */
export const formOf = (standing) => ({
  standing,
  typed: { choices: new Map(standing.proposals.filter(isAsked).map((one) => [one.id, untouched(one)])), checks: [], aside: [] },
  hasMoved: false,
});

/** Whether the person decided against a proposal before: such ones stand together, apart from their parts. @param {{ proposal: Proposal }} one */
export const isLeftOut = ({ proposal }) => proposal.stands === 'left_out';

/** @param {Typed} typed @param {string} id @param {Partial<Choice>} words @returns {Typed} */
const withChoice = (typed, id, words) => {
  const choice = typed.choices.get(id);
  return choice === undefined ? typed : { ...typed, choices: new Map(typed.choices).set(id, { ...choice, ...words, isTouched: true }) };
};

/** What was typed with a proposal taken, or left. @param {Typed} typed @param {string} id @param {boolean} isTaken */
export const withTick = (typed, id, isTaken) => withChoice(typed, id, { isTaken });

/** What was typed with a proposal taken and the command that the person wrote or picked for it. @param {Typed} typed @param {Pick<Proposal, 'id' | 'commands'>} proposal @param {string} text */
export const withCommand = (typed, proposal, text) => withChoice(typed, proposal.id, { isTaken: true, text, isOwn: text !== itsCommand(proposal) });

/** What was typed with an empty check more. @param {Typed} typed @returns {Typed} */
export const withCheck = (typed) => ({ ...typed, checks: withLast(typed.checks, { was: null, name: '', text: '' }) });

/** @param {Typed} typed @param {string} key @returns {Typed} */
export const withoutCheck = (typed, key) => ({ ...typed, checks: typed.checks.filter((row) => row.key !== key) });

/** What was typed with other words in a check. @param {Typed} typed @param {string} key @param {{ name?: string, text?: string }} words @returns {Typed} */
export const withCheckWords = (typed, key, words) => ({ ...typed, checks: typed.checks.map((row) => (row.key === key ? { ...row, ...words } : row)) });

/** The rows that the taken proposals change. @param {ProjectForm} form */
const taken = (form) => asked(form).flatMap(({ proposal: { part, row, now }, choice: { isTaken, text } }) => (isTaken && text !== now
  ? [{ part, name: row, was: now, command: text }]
  : []));

/** What the settings get from what is typed, in the order of the form. @param {ProjectForm} form @returns {readonly Line[]} */
export const linesOf = (form) => [
  ...taken(form),
  ...form.typed.checks.map(({ name, text }) => ({ part: CHECKS, name: name ?? '', was: null, command: text })),
];

/** What the person decided and did not come true: the rows as they took them, and those they left as they run. @param {Pick<ProjectForm, 'typed'>} form @returns {{ taken: readonly Row[], left: readonly Row[] }} */
export const unmetOf = ({ typed: { aside } }) => {
  const unmet = aside.filter(({ isMet }) => !isMet);
  return {
    taken: unmet.flatMap(({ proposal: { part, row }, choice: { isTaken, text } }) => (isTaken ? [{ part, name: row, command: text }] : [])),
    left: unmet.flatMap(({ proposal: { part, row, now }, choice: { isTaken } }) => (isTaken || now === null ? [] : [{ part, name: row, command: now }])),
  };
};

/** Whether a proposal comes again at the next look until the person says that they leave it. @param {Proposal} proposal */
const comesAgain = ({ stands }) => stands === 'new' || stands === 'changed' || stands === 'yours';

/** What is asked of the machine, as the request writes it: what the person takes, and what they leave of all that would be proposed again. @param {ProjectForm} form */
export const wantedOf = (form) => ({
  proposals: Object.fromEntries(asked(form).flatMap(({ proposal, choice: { isTaken, text, isOwn } }) => {
    if (isTaken) {
      return [[proposal.id, isOwn || text !== itsCommand(proposal) ? { set: text } : 'take']];
    }
    return comesAgain(proposal) ? [[proposal.id, 'leave']] : [];
  })),
  checks: form.typed.checks.map(({ name, text }) => ({ name, command: text })),
});

/**
 * Whether there is nothing to ask of the machine. A checkout without settings always asks: they are made, or the
 * machine says what they lack.
 * @param {ProjectForm} form
 */
export const asksNothing = (form) => form.standing.hasSettings
  && form.typed.checks.length === 0
  && asked(form).every(({ proposal, choice }) => !choice.isTaken && !comesAgain(proposal));

/** Something that cannot be so: its place, and the rule it breaks. @typedef {{ place: string, part: Part, fault: import('./machine-commands.js').Fault }} Stop */

/** The first command that the machine would not take. @param {ProjectForm} form @returns {Stop | null} */
export const stopOf = (form) => {
  const stops = asked(form).flatMap(({ proposal: { part }, choice: { isTaken, text }, place }) => {
    const { bytes, unfit } = BOUNDS[part];
    const fault = isTaken ? faultOf(text, bytesIn(text) > bytes, unfit) : null;
    return fault === null ? [] : [{ place, part, fault }];
  });
  return stops[0] ?? stopInRows(CHECKS, form.typed.checks);
};

/** The place of an own check by its name; the list of the checks where none has it. @param {Typed} typed @param {string | null} name @param {'name' | 'text'} field */
const checkPlace = ({ checks }, name, field) => {
  const row = checks.find((one) => one.name === name);
  return row === undefined ? CHECKS : `${CHECKS}.${row.key}.${field}`;
};

/**
 * The place in the form of what the machine does not take.
 * @param {ProjectForm} form
 * @param {import('./machine-project.js').ChoiceFault} fault
 */
export const placeOf = (form, fault) => {
  switch (fault.is) {
    case 'no_check':
      return CHECKS;
    case 'name_taken':
      return checkPlace(form.typed, fault.name, 'name');
    case 'row': {
      const { name, place: { part, field } } = fault;
      const its = name === null ? undefined : asked(form).find(({ proposal, choice }) => choice.isTaken && proposal.part === part && proposal.row === name);
      if (its !== undefined) {
        return its.place;
      }
      return name === null || part !== CHECKS ? part : checkPlace(form.typed, name, field === 'command' ? 'text' : 'name');
    }
    default:
      return asked(form).find(({ proposal }) => proposal.id === fault.id)?.place ?? CHECKS;
  }
};

/** Whether the form shows a place, so that what is wrong is said there. @param {ProjectForm} form @param {string} place */
export const isShown = (form, place) => place === CHECKS
  || form.typed.checks.some(({ key }) => place === `${CHECKS}.${key}.name` || place === `${CHECKS}.${key}.text`)
  || asked(form).some((one) => (place === one.proposal.part && !isLeftOut(one)) || (one.choice.isTaken && place === one.place));
