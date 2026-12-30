// @ts-check
/**
 * What the page of a run shows of going back: where the run went back, the ways to go back from its steps,
 * the mark over steps that the agent goes on without, and where words that wait have the run go back to.
 */

import { waitingPlace, wentBackWords } from './kanban-back-words.js';
import { Box } from './kanban-entry-parts.js';
import { Hidden, When } from './kanban-parts.js';
import { h } from './preact.js';

/** @typedef {import('./kanban-turns.js').Place} Place */

/** What the way to a place says, by what the place is. @type {Readonly<Record<Place['kind'], string>>} */
const WAYS = Object.freeze({ turn: 'Go on from here…', return: 'Go to where it was before' });

/**
 * What the ways back are drawn with.
 * @typedef {object} BackDrawing
 * @property {Date} now
 * @property {ReadonlyMap<number, Place>} places those that the run can go back to now, by the numbers of the
 *   steps they are at
 * @property {(place: Place) => void} goBack
 */

/**
 * The way back from a step, where there is one.
 * @param {{ seq: number, at: Date, drawing: BackDrawing }} props
 */
export function WayBack({ seq, at, drawing: { now, places, goBack } }) {
  const place = places.get(seq);
  return place === undefined ? null : h(
    'button',
    { type: 'button', class: 'mini', onClick: () => goBack(place) },
    WAYS[place.kind],
    h(Hidden, { children: [' ', h(When, { at, now })] }),
  );
}

/**
 * That the run went back, and the way to where it was before.
 * @param {{ seq: number, at: Date, what: import('./kanban-entries.js').WhatOf<'went_back'>, drawing: BackDrawing }} props
 */
export function WentBack({ seq, at, what, drawing }) {
  const { name, begins, files } = wentBackWords(what);
  return h(Box, {
    name,
    at,
    now: drawing.now,
    children: [
      begins === '' ? null : h('p', {}, `“${begins}”`),
      h('p', { class: 'hint' }, files),
      h(WayBack, { seq, at, drawing }),
    ],
  });
}

/** What is said over steps that the agent goes on without. @param {{ words: string }} props */
export const AsideMark = ({ words }) => h('p', { class: 'entry entry--note' }, words);

/**
 * Where words that wait have the run go back to.
 * @param {{
 *   back: import('./kanban-turns.js').GoingBack,
 *   run: import('./kanban-item.js').Run,
 *   steps: readonly import('./kanban-steps.js').Step[],
 *   now: Date,
 * }} props `steps` are those that are read
 */
export function BackLine({ back, run, steps, now }) {
  const { before, at, after } = waitingPlace(back, run, steps);
  return h('p', { class: 'tell__chosen' }, before, at === null ? null : h(When, { at, now }), after);
}
