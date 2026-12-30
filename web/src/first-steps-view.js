// @ts-check
/**
 * The card that leads a new member to their first run: the steps in their order, each ticked off once it
 * was taken, and beside them what is worth choosing in this browser.
 */

import { Hidden, Icon } from './kanban-parts.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./first-steps-rows.js').Row} Row */
/** @typedef {import('./first-steps-rows.js').How} How */

/** @param {{ how: How, copies: boolean }} props */
const Todo = ({ how: { says, command, link }, copies }) => [
  h('p', { class: 'first__says' }, says),
  command === undefined
    ? null
    : h(
      'div',
      { class: 'cmd first__command' },
      h('span', {}, command),
      copies ? h('button', { type: 'button', 'data-copy': command, 'aria-label': tr('Copy {command}', { command }) }, tr('Copy')) : null,
    ),
  link === undefined ? null : h('a', { class: 'first__link', href: link.to }, link.words),
];

/** @param {{ row: Row, copies: boolean }} props */
const Step = ({ row: { title, how }, copies }) => h(
  'li',
  { class: how === null ? 'first__step first__step--done' : 'first__step' },
  h('span', { class: 'first__mark' }, how === null ? h(Icon, { name: 'check' }) : null),
  h('div', { class: 'first__what' }, h('p', { class: 'first__title' }, title, how === null ? h(Hidden, { children: tr(': done') }) : null), how === null ? null : h(Todo, { how, copies })),
);

/**
 * @param {{ steps: readonly Row[], choices: readonly Row[], copies: boolean, onHide: () => void }} props `copies`: whether the
 *   browser lets the page write to the clipboard
 */
export const FirstStepsView = ({ steps, choices, copies, onHide }) => h(
  'section',
  { class: 'first', 'aria-labelledby': 'first-steps' },
  h(
    'div',
    { class: 'first__head' },
    h('h2', { id: 'first-steps', tabIndex: -1 }, tr('Get started')),
    h('p', {}, tr('Each step ticks itself off once it is taken. If you hide this, the settings show it again.')),
    h('button', { type: 'button', class: 'btn btn--small', onClick: onHide }, tr('Hide')),
  ),
  h(
    'div',
    { class: 'first__cols' },
    h('ol', { class: 'first__steps', 'aria-label': tr('To your first pull request') }, steps.map((row) => h(Step, { key: row.id, row, copies }))),
    h('div', { class: 'first__own' }, h('h3', { id: 'first-steps-browser' }, tr('In this browser')), h('ul', { class: 'first__steps', 'aria-labelledby': 'first-steps-browser' }, choices.map((row) => h(Step, { key: row.id, row, copies })))),
  ),
);
