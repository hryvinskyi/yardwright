// @ts-check
/**
 * The form of a new item: its words, how it is sorted, and how it relates to the open items that look
 * like it, once the server names them. It says when the project opens an issue for it by itself.
 */

import { filesIn } from './files-place.js';
import { ChosenFiles, PickFiles } from './kanban-attach-view.js';
import { awaitsLabel, withoutAwaited } from './kanban-awaited-labels.js';
import { filledWith } from './kanban-filled.js';
import { nameIn, offered } from './kanban-find-item.js';
import { Choice, Field, FilesStay, Publish, Sorting, Stops } from './kanban-form-parts.js';
import { LabelsField } from './kanban-label-picker.js';
import { copyOf, copyPicked, parentPicked } from './kanban-new-item.js';
import { opensIssue } from './kanban-publishing.js';
import { ANSWER, LONGEST_DESCRIPTION } from './kanban-requests.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';
import { LongText } from './writing-bar.js';

/** How an item can relate to a similar one, in words. */
const RELATIONS = Object.freeze([
  ['differs', tr('Different work')],
  ['same', tr('The same work')],
  ['follow_up', tr('Follows it up')],
  ['sibling', tr('Its sibling')],
  ['twin', tr('Its twin')],
]);

/**
 * Why an issue opens for an item without anyone asking; `null` when none does.
 * @param {import('./kanban-cards.js').Tracker} tracker
 * @param {string} severity
 * @returns {string | null}
 */
const because = (tracker, severity) => (opensIssue(tracker, severity)
  ? tracker.always
    ? tr('An issue with its title and description opens in the tracker, as for every item')
    : tr('An issue with its title and description opens in the tracker, as for every item of severity {severity}', { severity })
  : null);

/**
 * @param {{
 *   board: import('./kanban-cards.js').Board,
 *   similar: readonly import('./kanban-requests.js').Similar[],
 *   kept: import('./kanban-filled.js').Filled,
 * }} props
 */
const Relations = ({ board, similar, kept }) => h(
  'fieldset',
  { class: 'similar' },
  h('legend', {}, tr('Already open')),
  similar.map((item) => h(
    'div',
    { class: 'similar__row', key: item.id },
    h('label', { for: `kb-${ANSWER}${item.id}` }, h('span', { class: 'ref' }, nameIn(board.cards, String(item.id))), ' ', item.title),
    h(
      'select',
      { class: 'input', id: `kb-${ANSWER}${item.id}`, name: `${ANSWER}${item.id}`, required: true },
      h('option', { value: '' }, tr('Choose…')),
      RELATIONS.map(([kind, words]) => h(
        'option',
        { key: kind, value: kind, selected: kept.text(`${ANSWER}${item.id}`) === kind },
        words,
      )),
    ),
  )),
);

/** What the new item will be part of. @param {{ board: import('./kanban-cards.js').Board, parent: string }} props */
function Parent({ board, parent }) {
  const card = board.cards.find((one) => String(one.id) === parent);
  return [
    h('p', { class: 'dlg__item' }, tr('Part of {item}', { item: card === undefined ? `#${parent}` : offered(card) })),
    h('input', { type: 'hidden', name: 'parent', value: parent }),
  ];
}

/**
 * Why the form of a copy cannot be filled in yet, by how the read of its item goes.
 * @type {Readonly<Record<import('./kanban-brief.js').Brief['status'], string>>}
 */
const NOT_READ = Object.freeze({
  reading: tr('Reading the item…'),
  shown: tr('Reading the item…'),
  missing: tr('That item is not here any more.'),
  failed: tr('The item could not be read. Close this form and open it again.'),
});

/**
 * The form of a new item. A copy waits until its item is read, unless its text was typed before; and a
 * form whose label is being made waits for it, as the project does not have it before.
 * @param {import('./kanban-dialog.js').BodyProps} props
 * @returns {import('./kanban-dialog.js').Fields}
 */
export function useNewItem(props) {
  const { kanban, pick, draft, brief } = props;
  const stops = awaitsLabel(kanban, kanban.draft('new', null, pick)) ? tr('A label is being made…') : null;
  const filledIn = (/** @type {import('./kanban-dialog.js').BodyProps} */ given) => ({
    fields: [h(NewItem, given), h(Stops, { why: stops })],
    stops,
  });
  if (copyPicked(pick) === null || draft.length > 0) {
    return filledIn(props);
  }
  if (brief.item === null) {
    const unread = NOT_READ[brief.status];
    return { fields: h(Stops, { why: unread }), stops: unread };
  }
  return filledIn({ ...props, draft: copyOf(brief.item) });
}

/**
 * The files that go to the item once it is created.
 * @param {{ attaching: import('./kanban-uploads.js').Attaching, left: number }} props `left` is how many
 *   the item has that this one is a copy of
 */
function NewFiles({ attaching, left }) {
  const button = useRef(/** @type {HTMLButtonElement | null} */ (null));
  return h(
    'div',
    { class: 'field', role: 'group', 'aria-labelledby': 'kb-files' },
    h('div', { class: 'sec__head' }, h('span', { class: 'field__name', id: 'kb-files' }, tr('Files')), h(PickFiles, { attaching, words: tr('Add files'), button })),
    h(ChosenFiles, { attaching, button }),
    h('p', { class: 'hint' }, left === 0
      ? tr('Drop or paste them here, up to 10 MB each. Agents that work on the item read them too.')
      : tr('The files of the other item stay with it. Add here those this one needs.')),
  );
}

/** @param {import('./kanban-dialog.js').BodyProps} props */
function NewItem({ kanban, board: { choices }, board, pick, draft, similar, attaching, brief }) {
  const [kept] = useState(() => filledWith(draft));
  const title = useRef(/** @type {HTMLInputElement | null} */ (null));
  const parent = kept.text('parent') || parentPicked(pick);
  useLayoutEffect(() => title.current?.focus(), []);
  const [severity, setSeverity] = useState(kept.text('severity'));
  const [repository, setRepository] = useState(kept.text('repo'));
  const [publish, setPublish] = useState(kept.text('publish') !== '');
  const opens = choices.tracker === null ? null : because(choices.tracker, severity);
  return [
    parent === '' ? null : h(Parent, { board, parent }),
    h('input', { type: 'hidden', name: 'pick', value: pick }),
    h(Field, {
      id: 'kb-title',
      label: tr('Title'),
      children: h('input', {
        ref: title,
        class: 'input',
        id: 'kb-title',
        name: 'title',
        required: true,
        autocomplete: 'off',
        defaultValue: kept.text('title'),
      }),
    }),
    similar.length === 0 ? null : h(Relations, { board, similar, kept }),
    h(LongText, {
      id: 'kb-summary',
      name: 'summary',
      label: tr('What has to be true when it is done'),
      rows: 4,
      value: kept.text('summary'),
      maxLength: LONGEST_DESCRIPTION,
      files: filesIn(repository === '' ? [] : [repository], null),
    }),
    h(NewFiles, { attaching, left: copyPicked(pick) === null ? 0 : brief.item?.files.length ?? 0 }),
    h(Sorting, {
      id: 'kb',
      board,
      value: (name) => kept.text(name) || (name === 'priority' ? '2' : ''),
      onSeverity: setSeverity,
    }),
    h(LabelsField, {
      kanban,
      labels: choices.labels,
      kept,
      onNotMade: (name) => kanban.keep('new', null, withoutAwaited(kanban.draft('new', null, pick), name), pick),
    }),
    choices.repositories.length > 1
      ? h(Choice, {
        id: 'kb-repo',
        name: 'repo',
        label: tr('Repository'),
        names: choices.repositories,
        value: kept.text('repo'),
        none: tr('Not known yet'),
        onPick: setRepository,
      })
      : null,
    choices.tracker === null
      ? null
      : h(Publish, {
        words: tr('Open it in the tracker too'),
        ticked: publish,
        onTick: setPublish,
        because: opens,
      }),
    h(FilesStay, { goes: publish || opens !== null, files: attaching.choice.files }),
  ];
}
