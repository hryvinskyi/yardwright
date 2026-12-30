// @ts-check
/**
 * What the form of a start holds of the place where the run begins, and what a request says of it and of
 * the pull request that the run opens. Pure.
 */

import { markOf, pullAt, secondOf, wayOf } from './kanban-start-point.js';

/** @typedef {import('./kanban-filled.js').Filled} Filled */
/** @typedef {import('./kanban-start-point.js').Point} Point */
/** @typedef {import('./kanban-start-point.js').PointKind} PointKind */
/** @typedef {import('./kanban-starts.js').StartsKnown} StartsKnown */

/** The fields of a form that say where a run begins, by their names. */
const FIELDS = Object.freeze({ pull: 'from_pull', head: 'from_head', way: 'from_way', run: 'from_run' });

/**
 * What a form holds of each place.
 * @type {Readonly<Record<PointKind, (point: Point, known: StartsKnown) => import('./kanban-filled.js').Entries>>}
 */
const HOLDS = Object.freeze({
  base: () => [],
  pull: (point, known) => {
    const pull = pullAt(point, known);
    if (pull === null) {
      return [];
    }
    const second = secondOf(pull);
    return [
      [FIELDS.pull, String(pull.number)],
      [FIELDS.head, pull.head],
      [FIELDS.way, wayOf(point, pull)],
      ...(second !== null && point.agreed === markOf(pull) ? [/** @type {const} */ ([second, 'yes'])] : []),
    ];
  },
  run: ({ run }) => (run === null ? [] : [[FIELDS.run, run]]),
});

/**
 * What a form holds of the place chosen, as names and values.
 * @param {Point} point
 * @param {StartsKnown} known
 * @returns {import('./kanban-filled.js').Entries}
 */
export const pointEntries = (point, known) => HOLDS[point.kind](point, known);

/** Where the run is to begin, as a request says it; nothing for the base. @param {Filled} filled @returns {Record<string, unknown>} */
function fromSent(filled) {
  if (filled.text(FIELDS.run) !== '') {
    return { from: { run: filled.text(FIELDS.run) } };
  }
  return filled.text(FIELDS.pull) === '' ? {} : {
    from: {
      pull: {
        number: Number(filled.text(FIELDS.pull)),
        head: filled.text(FIELDS.head),
        way: filled.text(FIELDS.way),
        agreed: { their_branch: filled.text('their_branch') !== '', fork_code: filled.text('fork_code') !== '' },
      },
    },
  };
}

/**
 * Where a run begins and what is said of its pull request, as a request holds them: only what was chosen.
 * @param {Filled} filled
 * @returns {Record<string, unknown>}
 */
export const startSent = (filled) => ({
  ...fromSent(filled),
  ...Object.fromEntries(['base', 'branch', 'opens'].flatMap((name) => (filled.text(name) === '' ? [] : [[name, filled.text(name)]]))),
});
