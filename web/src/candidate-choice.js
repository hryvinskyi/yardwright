// @ts-check
/**
 * What a person chooses before changes are checked together: the place, the scenario, and which changes. What
 * changes the choice, what stops it from being sent, what the machine lacks for it, and the ask it makes. Pure.
 */

import { refusedWords } from './candidate-words.js';
import { tr } from './translate.js';

/** @typedef {import('./candidate-answers.js').Here} Here */
/** @typedef {import('./candidate-scenarios.js').Scenario} Scenario */
/** @typedef {import('./candidate-rows.js').CheckOf} CheckOf */

/**
 * @typedef {object} Choice
 * @property {string} place
 * @property {string | null} scenario by its name
 * @property {boolean} isByHand whether the person names the changes, where the project could list them
 * @property {readonly string[]} picked the branches of the changes, in the order in which they are joined
 * @property {string} typed the name of a branch that is not among the picked ones yet
 * @property {boolean} hasTyped whether the person typed in the field for it, which stays from then on
 */

/** The scenarios of a place. @param {Here | null} here @returns {readonly Scenario[]} */
export const scenariosOf = (here) => (here?.scenarios.is === 'told' ? here.scenarios.first : []);

/** Whether changes can be checked at a place: its machine answers, and its file names a scenario. @param {{ standing: string, here: Here | null }} place */
export const canCheckAt = ({ standing, here }) => standing !== 'silent' && standing !== 'refused' && scenariosOf(here).length > 0;

/** What is chosen as the form opens, or turns to another place. @param {{ id: string, here: Here | null }} place @returns {Choice} */
export const choiceAt = ({ id, here }) => ({ place: id, scenario: scenariosOf(here)[0]?.name ?? null, isByHand: false, picked: [], typed: '', hasTyped: false });

/** The scenario chosen, as its place tells of it now. @param {Choice} choice @param {Here | null} here @returns {Scenario | null} */
export const scenarioOf = (choice, here) => scenariosOf(here).find(({ name }) => name === choice.scenario) ?? null;

/** Whether the person names the changes. @param {Choice} choice @param {Scenario} scenario */
export const areNamed = ({ isByHand }, { listsChanges }) => isByHand || !listsChanges;

/** Adds a branch behind those that were picked. @param {Choice} choice @param {string} branch @returns {Choice} */
export const pick = (choice, branch) => (choice.picked.includes(branch) ? choice : { ...choice, picked: [...choice.picked, branch] });

/** @param {Choice} choice @param {string} branch @returns {Choice} */
export const takeOut = (choice, branch) => ({ ...choice, picked: choice.picked.filter((one) => one !== branch) });

/** Whether a pull request can be picked: a machine joins the branches of the project's own repository. @param {{ isFork: boolean }} pull */
export const canPick = ({ isFork }) => !isFork;

/** Picks a pull request, which is known by its branch. @param {Choice} choice @param {{ branch: string, isFork: boolean }} pull @returns {Choice} */
export const pickPull = (choice, pull) => (canPick(pull) ? pick(choice, pull.branch) : choice);

/** Adds the branch that was typed. @param {Choice} choice @returns {Choice} */
export const addTyped = (choice) => (choice.typed.trim() === '' ? choice : { ...pick(choice, choice.typed.trim()), typed: '' });

/** The most changes that are checked together. */
const MOST_CHANGES = 500;

/** What has the records of all candidates while it is at work. @type {readonly import('./candidate-answers.js').ProcessKind[]} */
const TAKE_RECORDS = ['check', 'again', 'remove'];

/** Whether the machine would refuse a check now. @param {Here} here */
const isAtWork = ({ isBusyInTerminal, processes }) => isBusyInTerminal || processes.some(({ kind, state }) => state.kind === 'runs' && TAKE_RECORDS.includes(kind));

/** Why the choice cannot be sent; `null` when it can. @param {Choice} choice @param {Here | null} here @returns {string | null} */
export function stopsOf(choice, here) {
  const scenario = scenarioOf(choice, here);
  if (here === null || scenario === null) {
    return tr('Choose a scenario.');
  }
  if (isAtWork(here)) {
    return refusedWords({ is: 'runs' }, '');
  }
  if (!areNamed(choice, scenario)) {
    return null;
  }
  if (choice.typed.trim() !== '') {
    return tr('Add the branch that you typed, or clear its field.');
  }
  if (choice.picked.length > MOST_CHANGES) {
    return tr('Pick {most} changes at most.', { most: MOST_CHANGES });
  }
  return choice.picked.length === 0 ? tr('Pick at least one change.') : null;
}

const NONE = Object.freeze({ first: Object.freeze([]), more: 0 });

/** The variables that the listener lacks for the choice, by what takes them. @param {Choice} choice @param {Scenario} scenario @returns {Pick<Scenario['lacks'], 'checks' | 'changes'>} */
export const lackingOf = (choice, scenario) => ({ checks: scenario.lacks.checks, changes: areNamed(choice, scenario) ? NONE : scenario.lacks.changes });

/** What the machine is asked for. @param {Choice} choice @param {Scenario} scenario @returns {CheckOf} */
export const bodyOf = (choice, scenario) => ({ scenario: scenario.name, changes: areNamed(choice, scenario) ? { branches: choice.picked } : 'listed' });
