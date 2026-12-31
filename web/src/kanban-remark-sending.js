// @ts-check
/**
 * Saying the remarks on what a run changed to its agent: all of them in one message, after what waits
 * for the agent already. When no answer comes, nobody knows whether the agent has it. The same message
 * goes again then under the same key, so that the agent is told once.
 */

import { filledWith } from './kanban-filled.js';
import { messageOf } from './kanban-remarks.js';
import { REVIEW_WAITS } from './kanban-review-request.js';
import { isTooLate, roomOfWords, roomToSay, tooLongText } from './kanban-words.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-remarks.js').Remark} Remark */

/** Why nothing goes to the agent now. @type {Readonly<Record<import('./kanban-words.js').Room, string>>} */
const HELD = Object.freeze({
  write: '',
  waits: '',
  rests: '',
  taken: tr('The agent is given something else now. Send the remarks once it has that.'),
  asks: tr('The agent waits for an answer to its questions. Answer them first.'),
  held: tr('The agent waits for an answer to its questions. Answer them first.'),
  unheard: tr('The run ended, so its agent will not hear them.'),
  gone: tr('The run has no claim on the item any more, so its agent will not hear them.'),
  over: tr('The run ended, so its agent will not hear them.'),
});

/**
 * What there is to do about the remarks on a run.
 * @typedef {object} Outlook
 * @property {string} text what the agent is told
 * @property {string} insteadOf the key of the words that wait and are told again in `text`
 * @property {string} note what becomes of them; `''` when that goes without saying
 * @property {string} why why they cannot be sent, or were not; `''` when nothing is in the way
 * @property {boolean} canGo whether they can be sent now
 * @property {boolean} isOver whether no agent will ever hear them
 */

/**
 * @param {object} given
 * @param {Pick<import('./kanban-item.js').Run, 'standing' | 'ended'>} given.run
 * @param {import('./kanban-whose.js').RunClaim} given.claim
 * @param {Pick<import('./kanban-steps.js').WaitingWords, 'key' | 'text' | 'taken' | 'forReviewer'> | null} given.words what waits for the run
 * @param {readonly Remark[]} given.remarks
 * @param {readonly string[]} given.paths the changed files in their order
 * @param {import('./kanban-remarks.js').Going | null} given.going the message that said them last without an answer
 * @param {string} given.refused why they were not sent the last time
 * @returns {Outlook}
 */
export function outlookOf({ run, claim, words, remarks, paths, going, refused }) {
  const room = words === null ? roomToSay(run, claim) : roomOfWords(run, words, claim);
  const held = HELD[room] || (words !== null && words.forReviewer !== null ? REVIEW_WAITS : '');
  const own = messageOf(remarks, paths);
  const anew = words === null ? { text: own, insteadOf: '' } : { text: `${words.text}\n\n${own}`, insteadOf: words.key };
  const { text, insteadOf } = going ?? anew;
  const longer = tooLongText(text);
  const tooLong = longer === '' ? '' : `${longer} ${tr('Shorten or remove some of it.')}`;
  const notes = [
    ...(words === null ? [] : [tr('The agent hears what already waits for it first.')]),
    ...(run.standing.state === 'waiting_for_person' ? [tr('The agent hears them once you have the run go on.')] : []),
  ];
  return {
    text,
    insteadOf,
    note: held === '' ? notes.join(' ') : '',
    why: held || tooLong || refused,
    canGo: held === '' && tooLong === '',
    isOver: isTooLate(room),
  };
}

/**
 * @param {object} deps
 * @param {ReturnType<typeof import('./kanban-remark-box.js').createRemarkBox>} deps.box
 * @param {ReturnType<typeof import('./kanban-sending.js').createSending>['send']} deps.send
 * @param {() => string} deps.newKey a name nobody else gives to a sending
 * @param {() => void} deps.redraw
 */
export function createRemarkSending({ box, send, newKey, redraw }) {
  /** Why the remarks on a run were not sent, with those it is about. @type {Map<string, { why: string, remarks: readonly Remark[] }>} */
  const refusals = new Map();

  return {
    /** Why the remarks on a run were not sent; it is about none of them once they are others. @param {string} run */
    why(run) {
      const refusal = refusals.get(run);
      return refusal?.remarks === box.of(run) ? refusal.why : '';
    },

    /**
     * Says the remarks on a run; they are put away once the server has them.
     * @param {import('./kanban-requests.js').Subject} subject the item in whose window they are
     * @param {string} run
     * @param {Pick<Outlook, 'text' | 'insteadOf'>} message
     */
    async say(subject, run, { text, insteadOf }) {
      const remarks = box.of(run);
      const earlier = box.going(run);
      const going = earlier ?? { key: newKey(), text, insteadOf };
      box.setGoing(run, going);
      refusals.delete(run);
      const filled = filledWith([['run', run], ['key', going.key], ['text', going.text], ['instead_of', going.insteadOf]]);
      const answer = await send('remark', subject, filled, [], run);
      if (answer.kind === 'done') {
        box.drop(run, remarks);
        return;
      }
      if (box.of(run) === remarks) {
        box.setGoing(run, { refused: null, lost: going, unsent: earlier }[answer.end]);
      }
      refusals.set(run, { why: answer.why, remarks });
      redraw();
    },
  };
}
