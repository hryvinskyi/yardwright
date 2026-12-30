// @ts-check
/** The dialog that deletes what a run left on its machine. */

import { shortCommit } from './kanban-changes.js';
import { deletionWords } from './kanban-delete-work.js';
import { FormDialog } from './kanban-form-dialog.js';
import { Stops } from './kanban-form-parts.js';
import { SignIn } from './kanban-parts.js';
import { RunWays } from './kanban-run-forms.js';
import { Theirs } from './kanban-start-parts.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {ReturnType<typeof import('./kanban-delete-work.js').createDeletion>} DeletionDesk */

/**
 * Says what goes and what stays before anything is asked, and names the commits that are nowhere else before they
 * go. The focus stays on its button while the machine works, so its answers take it nowhere.
 * @param {{ desk: Pick<DeletionDesk, 'send' | 'close'>, known: ReturnType<DeletionDesk['known']> }} props
 */
export function DeleteWork({ desk, known: { of, told } }) {
  if (of === null) {
    return null;
  }
  const { goes, note, signsIn, stops, send, commits, more, ways } = deletionWords(of, told);
  const isUnderWay = told.answer?.standing === 'deleting';
  return h(
    FormDialog,
    {
      title: tr('Delete the work of a run'),
      send,
      ends: true,
      busy: false,
      stops,
      close: desk.close,
      putAway: { words: isUnderWay ? tr('Close') : tr('Cancel'), run: desk.close },
      submit: desk.send,
      children: [
        h('p', { key: 'of', class: 'dlg__item' }, h(Theirs, { text: of.name })),
        h('p', { key: 'goes' }, goes),
        h('p', { key: 'stays' }, tr('The record of the run and its steps stay in yw. Nothing is deleted on GitHub.')),
        h('p', { key: 'back', class: 'dim' }, tr('What is deleted cannot be brought back. Commits that are nowhere else go only once you agree to that. If a tree holds changes that are in no commit, nothing is deleted.')),
        h(
          'div',
          { key: 'told', class: 'delete-work', role: 'status' },
          note === null ? null : h('p', { class: 'form-error' }, h(Theirs, { text: note }), signsIn ? [' ', h(SignIn, { key: 'sign-in' })] : null),
          commits.length === 0 ? null : [
            h('p', { key: 'lost' }, h('b', {}, commits.length === 1 && more === null ? tr('This commit is nowhere else, and would be lost:') : tr('These commits are nowhere else, and would be lost:'))),
            h('ul', { key: 'commits', class: 'lost-commits' }, commits.map(({ commit, title }) => h('li', { key: commit }, h('span', { class: 'mono faint', title: commit }, shortCommit(commit)), ' ', h(Theirs, { text: title })))),
            more === null ? null : h('p', { key: 'more', class: 'dim' }, more),
          ],
        ),
        h(Stops, { key: 'stops', why: stops }),
        h(RunWays, { key: 'ways', ways }),
      ],
    },
  );
}
