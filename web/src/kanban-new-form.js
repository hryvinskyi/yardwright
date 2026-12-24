// @ts-check
/**
 * The form of a new item: its words, how it is sorted, and how it relates to the open items that look
 * like it, once the server names them. It says when the project opens an issue for it by itself.
 */

import { opensIssue } from './kanban-cards.js';
import { filledWith } from './kanban-filled.js';
import { Choice, Field, Publish, Sorting } from './kanban-form-parts.js';
import { ANSWER } from './kanban-requests.js';
import { h, useState } from './preact.js';

/** How an item can relate to a similar one, in words. */
const RELATIONS = Object.freeze([
  ['differs', 'Different work'],
  ['same', 'The same work'],
  ['follow_up', 'Follows it up'],
  ['sibling', 'Its sibling'],
  ['twin', 'Its twin'],
]);

/**
 * Why an issue opens for an item without anyone asking; `null` when none does.
 * @param {import('./kanban-cards.js').Tracker} tracker
 * @param {string} severity
 * @returns {string | null}
 */
const because = (tracker, severity) => (opensIssue(tracker, severity)
  ? `An issue with its title and description opens in the tracker, as for every item${tracker.always ? '' : ` of severity ${severity}`}`
  : null);

/**
 * @param {{
 *   similar: readonly import('./kanban-requests.js').Similar[],
 *   kept: import('./kanban-filled.js').Filled,
 * }} props
 */
const Relations = ({ similar, kept }) => h(
  'fieldset',
  { class: 'similar' },
  h('legend', {}, 'Already open'),
  similar.map((item) => h(
    'div',
    { class: 'similar__row', key: item.id },
    h('label', { for: `kb-${ANSWER}${item.id}` }, h('span', { class: 'ref' }, `#${item.id}`), ' ', item.title),
    h(
      'select',
      { class: 'input', id: `kb-${ANSWER}${item.id}`, name: `${ANSWER}${item.id}`, required: true },
      h('option', { value: '' }, 'Choose…'),
      RELATIONS.map(([kind, words]) => h(
        'option',
        { key: kind, value: kind, selected: kept.text(`${ANSWER}${item.id}`) === kind },
        words,
      )),
    ),
  )),
);

/** @param {import('./kanban-dialog.js').BodyProps} props */
export function NewItem({ board: { choices }, board, draft, similar }) {
  const [kept] = useState(() => filledWith(draft));
  const [severity, setSeverity] = useState(kept.text('severity'));
  const [publish, setPublish] = useState(kept.text('publish') !== '');
  return [
    h(Field, {
      id: 'kb-title',
      label: 'Title',
      children: h('input', {
        class: 'input',
        id: 'kb-title',
        name: 'title',
        required: true,
        autocomplete: 'off',
        defaultValue: kept.text('title'),
      }),
    }),
    similar.length === 0 ? null : h(Relations, { similar, kept }),
    h(Field, {
      id: 'kb-summary',
      label: 'What has to be true when it is done',
      children: h('textarea', {
        class: 'textarea',
        id: 'kb-summary',
        name: 'summary',
        rows: 4,
        defaultValue: kept.text('summary'),
      }),
    }),
    h(Sorting, {
      id: 'kb',
      board,
      value: (name) => kept.text(name) || (name === 'priority' ? '2' : ''),
      onSeverity: setSeverity,
    }),
    choices.repositories.length > 1
      ? h(Choice, {
        id: 'kb-repo',
        name: 'repo',
        label: 'Repository',
        names: choices.repositories,
        value: kept.text('repo'),
        none: 'Not known yet',
      })
      : null,
    choices.tracker === null
      ? null
      : h(Publish, {
        words: 'Open it in the tracker too',
        ticked: publish,
        onTick: setPublish,
        because: because(choices.tracker, severity),
      }),
  ];
}
