// @ts-check
/** Sentences that belong together, one below the other. */

import { h } from './preact.js';

/** @param {{ lines: readonly string[] }} props */
export const SaidLines = ({ lines }) => h('ul', { class: 'said-lines' }, lines.map((line) => h('li', { key: line }, line)));
