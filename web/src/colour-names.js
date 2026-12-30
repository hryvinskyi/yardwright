// @ts-check
/** What the colours of labels and projects are called. */

import { tr } from './translate.js';

/** @type {Readonly<Record<import('./kanban-labels.js').Colour, string>>} */
export const COLOUR_NAMES = Object.freeze({
  gray: tr('gray'),
  red: tr('red'),
  orange: tr('orange'),
  green: tr('green'),
  teal: tr('teal'),
  blue: tr('blue'),
  violet: tr('violet'),
  pink: tr('pink'),
});
