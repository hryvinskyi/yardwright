// @ts-check
/** What stands above the list of the runs: whose they are, on which machine, which of them, their order and the search. */

import { ALL_RUNS, SHOWS, SORTS, WHOSE, FIRST, addressOf, narrows } from './agents-place.js';
import { Segment, oneOfList } from './choices-view.js';
import { Icon } from './kanban-parts.js';
import { h } from './preact.js';
import { LONGEST_WORDS } from './run-list.js';
import { tr, trOf } from './translate.js';

/** @typedef {import('./agents-place.js').Place} Place */

/** @type {Readonly<Record<import('./agents-place.js').Whose, string>>} */
const WHOSE_WORDS = Object.freeze({ mine: trOf('the runs of the viewer', 'Mine'), all: trOf('the runs of all', 'Everyone') });

/** @type {Readonly<Record<import('./agents-place.js').Show, string>>} */
export const SHOW_WORDS = Object.freeze({
  all: trOf('runs', 'All'), waits: tr('Waiting for a person'), works: tr('At work'), over: trOf('a run', 'Over'), archived: tr('Archived'),
});

/** @type {Readonly<Record<import('./agents-place.js').Sort, string>>} */
const SORT_WORDS = Object.freeze({ changed: tr('Last changed'), started: tr('Last started'), name: tr('Name') });

/**
 * The name of the machine whose runs alone are asked for: as these runs say, else as it says itself while it
 * listens. `null` when neither does.
 * @param {Pick<import('./runs-store.js').RunsState, 'place' | 'list' | 'control'>} state
 * @returns {string | null}
 */
export function hostOf({ place, list, control }) {
  const known = [list?.machine, ...control.machines].find((machine) => machine?.id === place.machine);
  return known?.host ?? null;
}

/**
 * @param {{ runs: import('./runs-store.js').Runs, state: import('./runs-store.js').RunsState }} props
 */
export function RunsFilters({ runs, state }) {
  const { place } = state;
  const on = tr('On {host}', { host: hostOf(state) ?? tr('one machine') });
  /** The button goes with what it takes off, so the focus moves to the search first. @param {Partial<Place>} change */
  const without = (change) => (/** @type {MouseEvent} */ { currentTarget }) => {
    const search = currentTarget instanceof HTMLButtonElement ? currentTarget.form?.elements.namedItem('q') : null;
    if (search instanceof HTMLElement) {
      search.focus();
    }
    runs.narrow(change);
  };
  /** @param {Partial<Place>} change @param {string} words @param {boolean} on */
  const choice = (change, words, on) => ({
    words,
    on,
    href: addressOf({ ...place, ...change }),
    pick: () => runs.narrow(change),
  });
  return h(
    'form',
    {
      class: 'runs-filter',
      role: 'search',
      'aria-label': tr('Filter the runs'),
      onSubmit: (/** @type {Event} */ event) => event.preventDefault(),
    },
    h(Segment, { label: tr('Whose'), choices: WHOSE.map((whose) => choice(whose === 'all' ? { whose, machine: ALL_RUNS.machine } : { whose }, WHOSE_WORDS[whose], place.whose === whose)) }),
    place.machine === ALL_RUNS.machine ? null : h(
      'button',
      {
        type: 'button',
        class: 'btn runs-filter__machine',
        title: tr('Show the runs of every machine'),
        'aria-label': tr('{on}: show the runs of every machine', { on }),
        onClick: without({ machine: ALL_RUNS.machine }),
      },
      h('span', {}, on),
      h(Icon, { name: 'cross' }),
    ),
    h(Segment, { label: tr('Which'), choices: SHOWS.map((show) => choice({ show }, SHOW_WORDS[show], place.show === show)) }),
    h('input', {
      class: 'search',
      type: 'search',
      name: 'q',
      value: place.q,
      maxLength: LONGEST_WORDS,
      placeholder: tr('Name, title, number…'),
      'aria-label': tr('Find a run'),
      onInput: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLInputElement) {
          runs.narrow({ q: currentTarget.value });
        }
      },
    }),
    oneOfList({
      label: tr('Order the runs'),
      value: place.sort,
      options: SORTS,
      words: (one) => SORT_WORDS[one],
      on: place.sort !== FIRST.sort,
      pick: (sort) => runs.narrow({ sort }),
    }),
    narrows(place) ? h('button', { type: 'button', class: 'mini', onClick: without(ALL_RUNS) }, tr('Clear filters')) : null,
  );
}
