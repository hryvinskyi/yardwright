// @ts-check
/**
 * The remarks that are not sent yet, to be sent together; and once they wait for an agent that hears
 * them only when the run goes on, the way to have it go on.
 */

import { SendButton } from './connection-view.js';
import { GO_ON } from './kanban-moves.js';
import { outlookOf } from './kanban-remark-sending.js';
import { roomOfWords } from './kanban-words.js';
import { h, useLayoutEffect } from './preact.js';
import { tr, trCount, trWith } from './translate.js';

/**
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   item: import('./kanban-item.js').Item,
 *   run: import('./kanban-item.js').Run,
 *   words: import('./kanban-steps.js').WaitingWords | null,
 *   paths: readonly string[],
 *   claim: import('./kanban-whose.js').RunClaim,
 *   writable: boolean,
 * }} props `paths` are the changed files in their order
 */
export function RemarkBar({ kanban, item, run, words, paths, claim, writable }) {
  const { remarks: box, remarkSending } = kanban;
  const remarks = box.of(run.run);
  const going = box.going(run.run);
  const { sending } = kanban.progress('remark', item.id, run.run);
  // An answer can be lost on its way: the remarks are sent when they are among what waits.
  const isSent = !sending && going !== null && words !== null && words.key === going.key;
  useLayoutEffect(() => {
    if (isSent) {
      box.drop(run.run, remarks);
    }
  }, [isSent]);
  if (remarks.length === 0 || isSent) {
    return writable && words !== null && roomOfWords(run, words, claim) === 'rests'
      ? h(
        'div',
        { class: 'remark-bar', role: 'group', 'aria-label': words.forReviewer === null ? tr('What waits for the agent') : tr('What waits for a reviewer') },
        h('p', {}, words.forReviewer === null
          ? tr('What you said waits for the agent. It hears it once you have the run go on.')
          : tr('Your request for a review waits. The reviewer looks once you have the run go on.')),
        h('button', { type: 'button', class: 'btn btn--pri', onClick: () => kanban.ask('resume', item.id, run.run) }, GO_ON.label),
      )
      : null;
  }
  const { text, insteadOf, note, why, canGo, isOver } = outlookOf({
    run, claim, words, remarks, paths, going, refused: sending ? '' : remarkSending.why(run.run),
  });
  return h(
    'div',
    { class: 'remark-bar', role: 'group', 'aria-label': tr('Remarks') },
    h('p', {}, trWith('{remarks} not sent yet.', { remarks: h('b', {}, trCount('1 remark', '{count} remarks', remarks.length)) }), note === '' ? '' : ` ${note}`),
    h('div', { role: 'alert' }, why === '' ? null : h('p', {}, why)),
    isOver
      ? h('button', { type: 'button', class: 'btn', onClick: () => box.drop(run.run, remarks) }, tr('Put them away'))
      : h(SendButton, {
        type: 'button',
        class: 'btn btn--pri',
        disabled: sending || !canGo,
        onClick: () => remarkSending.say({ id: item.id, label: item.ticket.label }, run.run, { text, insteadOf }),
      }, tr('Send to the agent')),
  );
}
