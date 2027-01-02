// @ts-check
/** A line for a terminal, or a path, with a button that copies it. */

import { h } from './preact.js';
import { tr } from './translate.js';

/** @param {{ command: string, copies: boolean }} props `copies`: whether the browser lets the page write to the clipboard */
export const Command = ({ command, copies }) => h(
  'div',
  { class: 'cmd' },
  h('span', { title: command }, command),
  copies ? h('button', { type: 'button', 'data-copy': command, 'aria-label': tr('Copy {command}', { command }) }, tr('Copy')) : null,
);
