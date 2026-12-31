// @ts-check
/**
 * The form of a project once the project or its settings are others than those the person was shown: which
 * proposal is which by now, and what becomes of what the person decided. Pure.
 */

import { asked, isAsked, itsCommand, untouched } from './machine-project-form.js';
import { whereNow } from './machine-rows.js';

/** @typedef {import('./machine-project.js').Proposal} Proposal */
/** @typedef {import('./machine-project.js').Standing} Standing */
/** @typedef {import('./machine-project-form.js').Choice} Choice */
/** @typedef {import('./machine-project-form.js').Decision} Decision */
/** @typedef {import('./machine-project-form.js').ProjectForm} ProjectForm */

/** Whether two proposals run the same. @param {Proposal} one @param {Proposal} other */
const runTheSame = ({ commands }, other) => commands.length === other.commands.length
  && commands.every(({ text }, at) => text === other.commands[at]?.text);

/** Whether the project calls two proposals the same: of several such ones, the number in the id goes by their order. @param {Proposal} one @param {Proposal} other */
const isNamesake = (one, other) => one.part === other.part && one.root === other.root && one.kind === other.kind && one.name === other.name;

/** @param {Proposal} one @param {readonly Proposal[]} all */
const isAlone = (one, all) => !all.some((other) => other !== one && isNamesake(one, other));

/**
 * How a proposal is known again.
 * @param {readonly Proposal[]} before
 * @param {readonly Proposal[]} now
 * @returns {import('./machine-rows.js').Likeness<Proposal>['knownBy']}
 */
const knownBy = (before, now) => [
  (one, other) => one.id === other.id && runTheSame(one, other),
  (one, other) => isNamesake(one, other) && runTheSame(one, other),
  (one, other) => one.id === other.id && isAlone(one, before) && isAlone(other, now),
];

/** Whether a proposal is as it was, so that what a machine recommended of it still holds. @param {Proposal} one @param {Proposal} other */
const saysTheSame = (one, other) => runTheSame(one, other)
  && one.now === other.now
  && one.runs.length === other.runs.length
  && one.runs.every(({ text, more }, at) => text === other.runs[at]?.text && more === other.runs[at]?.more);

/** The command of a decision: what the project names by now, unless it is the person's own. @param {Pick<Decision, 'choice'>} decision @param {Proposal} next */
const commandNow = ({ choice: { text, isOwn } }, next) => (isOwn || next.commands.some((one) => one.text === text)
  ? text
  : itsCommand(next));

/** Whether the settings run what a decision asks for. @param {Pick<Decision, 'choice' | 'was'>} decision @param {Proposal | null} next */
const isMet = (decision, next) => {
  const { choice: { isTaken }, was } = decision;
  if (next === null) {
    return !isTaken;
  }
  return next.now === (isTaken ? commandNow(decision, next) : was);
};

/**
 * The form beside another standing. What the person said of a proposal holds whenever there is something to decide
 * about it, with the command that the project names by now unless they chose their own. Where they said nothing,
 * the machine may recommend something else as soon as the proposal is another. While nothing can be asked for a
 * decision it is kept aside: what they said, for when it is proposed again, and what the settings do not have, to be
 * told.
 * @param {ProjectForm} form
 * @param {Standing} standing
 * @returns {ProjectForm}
 */
export const movedTo = (form, standing) => {
  const { typed: { checks, aside } } = form;
  const now = standing.proposals;
  const decided = [
    ...asked(form).map(({ proposal, choice }) => ({ proposal, choice, was: proposal.now })),
    ...aside,
  ];
  const before = decided.map(({ proposal }) => proposal);
  const where = whereNow({ knownBy: knownBy([...new Set([...form.standing.proposals, ...before])], now) }, before, now);
  const came = decided.map((decision, at) => ({ decision, next: now[where[at] ?? -1] ?? null }));
  /** @param {Proposal} proposal @returns {Choice} */
  const choiceOf = (proposal) => {
    const its = came.find(({ next }) => next === proposal);
    return its !== undefined && (its.decision.choice.isTouched || saysTheSame(its.decision.proposal, proposal))
      ? { ...its.decision.choice, text: commandNow(its.decision, proposal) }
      : untouched(proposal);
  };
  return {
    standing,
    typed: {
      choices: new Map(now.filter(isAsked).map((proposal) => [proposal.id, choiceOf(proposal)])),
      checks,
      aside: came.flatMap(({ decision: { proposal, choice, was }, next }) => {
        const its = { proposal: next ?? proposal, choice, was, isMet: isMet({ choice, was }, next) };
        return (next !== null && isAsked(next)) || (its.isMet && !choice.isTouched) ? [] : [its];
      }),
    },
    hasMoved: true,
  };
};
