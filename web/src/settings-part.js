// @ts-check
/** What each part of the settings is drawn in. */

import { h } from './preact.js';

/**
 * A part of the page, with where its choices are kept.
 * @param {{ id: string, title: string, says: string, children?: import('./preact.js').ComponentChildren }} props
 */
export const Part = ({ id, title, says, children }) => h(
  'section',
  { class: 'settings__part', 'aria-labelledby': id },
  h('h2', { id }, title),
  h('p', { class: 'hint' }, says),
  children,
);
