// @ts-check
/** What the form of a pipeline says: of the kinds of steps, of what leads to a step, and of why one cannot be so. Pure. */

import { tr, trAnyOf } from './translate.js';

/** @typedef {import('./machine-pipelines.js').Step} Step */
/** @typedef {import('./machine-pipelines.js').Tried} Tried */
/** @typedef {import('./machine-pipelines.js').End} End */

/** What a step does, and what that means. @type {Readonly<Record<string, { name: string, says: string } | undefined>>} */
const KINDS = Object.freeze({
  answer: { name: tr('Answer'), says: tr('The agent reads the files, changes none and answers in words.') },
  approval: { name: tr('Approval'), says: tr('You approve the answer before it, or say what to change in it.') },
  decision: { name: tr('Decision'), says: tr('You read the answer and decide what follows.') },
  work: { name: tr('Work'), says: tr('The agent changes the files.') },
  checks: { name: tr('Checks'), says: tr('Commands judge the work.') },
  review: { name: tr('Review'), says: tr('Another agent judges the work.') },
});

/** @param {string} does */
export const kindName = (does) => KINDS[does]?.name ?? does;

/** @param {string} does */
export const kindSays = (does) => KINDS[does]?.says ?? tr('This page does not know such a step. Its text shows all of it.');

/** Why a field cannot be so. @type {Readonly<Record<import('./machine-pipelines-form.js').Fault, string>>} */
export const FAULTS = Object.freeze({
  run: tr('The step has no command. Add one, or have the required checks run.'),
  attempts: tr('This is a number from 1 to 10, or nothing.'),
});

/** The same where the field is not in sight. @param {{ step: string, field: import('./machine-pipelines-form.js').Fault }} stop */
export const stopSaid = ({ step, field }) => ({
  run: tr('No run can follow this yet: step {step} has no command.', { step }),
  attempts: tr('No run can follow this yet: how many times step {step} may refuse the work is no number from 1 to 10.', { step }),
})[field];

/** What a run comes to. @type {Readonly<Record<End, string>>} */
export const ENDS = Object.freeze({ pull_request: tr('A pull request'), answer: tr('The answer, without a pull request') });

/** What has to come before a step. @param {Pick<Step, 'when'>} step @returns {readonly string[]} */
export const ledBy = ({ when }) => Object.entries(when).map(([named, allowed]) => tr('When {step} comes to {outcomes}', { step: named, outcomes: trAnyOf(allowed) }));

/** Whether a run takes a step. @type {Readonly<Record<Tried['passage'], string>>} */
export const PASSAGES = Object.freeze({ taken: tr('Taken'), left_out: tr('Left out'), not_known: tr('Not known yet') });

/** Why a run leaves a step out, or may. @param {Tried} tried @returns {string | null} */
export const becauseSaid = ({ passage, because }) => {
  if (because === null) {
    return null;
  }
  if (because === 'files') {
    return passage === 'not_known' ? tr('The changed files decide.') : tr('No such file changed.');
  }
  return passage === 'not_known' ? tr('What {step} comes to decides.', { step: because.step }) : tr('By what {step} comes to.', { step: because.step });
};
