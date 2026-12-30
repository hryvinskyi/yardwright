// @ts-check
/**
 * What a reviewer found, chosen by a person to be said to the agent: which findings can be chosen, and the
 * words they make in the form of the person. Pure.
 */

import { lineWords } from './kanban-line-places.js';
import { placeWords, printed } from './kanban-remarks.js';
import { REVIEW_WAITS } from './kanban-review-request.js';
import { isWithPeople } from './kanban-runs.js';
import { startOf } from './kanban-words-form.js';
import { roomOfWords, roomToSay, tooLongText } from './kanban-words.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-steps.js').Finding} Finding */
/** @typedef {import('./kanban-steps.js').WaitingWords} WaitingWords */

/**
 * A finding that a person ticked.
 * @typedef {object} Picked
 * @property {number} seq the number of the step with its review
 * @property {number} place where it stands among the findings of that review
 * @property {Finding} finding
 */

/** What names a finding of a run. @param {Pick<Picked, 'seq' | 'place'>} at */
export const findingKey = ({ seq, place }) => `${seq} ${place}`;

/** Where a finding is, in the words of a message. @param {Pick<Finding, 'path' | 'line'>} finding */
export const findingPlace = ({ path, line }) => placeWords(path, lineWords({ side: 'now', line }));

/**
 * What was found, as the agent reads it; where a part of it is missing, how much.
 * @param {import('./kanban-steps.js').StepText} text
 */
const foundText = ({ start, leftOut, end }) => (leftOut === 0
  ? start.trim()
  : [start.trim(), `… ${leftOut} bytes left out …`, end.trim()].filter((part) => part !== '').join('\n'));

/**
 * Findings as they are said to the agent, in the order they were found.
 * @param {readonly Picked[]} picked
 * @returns {string}
 */
export const textOfFindings = (picked) => printed([...picked]
  .sort((one, other) => one.seq - other.seq || one.place - other.place)
  .map(({ finding }) => `${findingPlace(finding)}\n${foundText(finding.text)}`)
  .join('\n\n'));

/**
 * What stands in a form, with findings under it and room for more words under them.
 * @param {string} before
 * @param {string} findings as `textOfFindings` words them
 * @returns {string}
 */
export const withFindings = (before, findings) => `${before.trim() === '' ? '' : `${before.trimEnd()}\n\n`}${findings}\n\n`;

/**
 * Whether findings can be chosen for the agent of a run: while its pull request waits for the person, and
 * nothing is on its way to the agent.
 * @param {Pick<import('./kanban-item.js').Run, 'standing' | 'ended'>} run
 * @param {Pick<WaitingWords, 'taken'> | null} words what waits for the run
 * @param {import('./kanban-whose.js').RunClaim} claim
 * @returns {boolean}
 */
export function canPickFindings(run, words, claim) {
  const room = words === null ? roomToSay(run, claim) : roomOfWords(run, words, claim);
  return isWithPeople(run.standing) && (room === 'write' || room === 'rests');
}

/**
 * Why the ticked findings cannot be put into the form; `''` when nothing is in the way.
 * @param {object} given
 * @param {Pick<WaitingWords, 'key' | 'text' | 'forReviewer'> | null} given.words what waits for the run
 * @param {import('./kanban-filled.js').Filled} given.typed what stands in the form
 * @param {readonly Picked[]} given.picked
 * @returns {{ why: string }}
 */
export function findingsOutlook({ words, typed, picked }) {
  if (words !== null && words.forReviewer !== null) {
    return { why: REVIEW_WAITS };
  }
  const tooLong = tooLongText(withFindings(startOf(typed, words), textOfFindings(picked)).trimEnd());
  return { why: tooLong === '' ? '' : `${tooLong} ${tr('Untick some findings, or shorten what you wrote.')}` };
}
