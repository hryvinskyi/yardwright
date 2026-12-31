// @ts-check
/**
 * The page of the agents: its title, the switch between the office where they work and the list of their
 * runs, and the one of the two that is in sight. The switch says how many runs are new to the viewer.
 */

import { addressOf } from './agents-place.js';
import { OfficeTop, OfficeView } from './agents-view.js';
import { Segment } from './choices-view.js';
import { h, useState } from './preact.js';
import { RunsFilters } from './runs-filters.js';
import { RunsView } from './runs-view.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./agents-place.js').View} View */

/**
 * @param {{ place: import('./agents-place.js').Place, unseen: number, turnTo: (view: View) => void }} props
 */
function Views({ place, unseen, turnTo }) {
  const choice = (/** @type {View} */ view, /** @type {string} */ words) => ({
    words,
    href: addressOf({ ...place, view }),
    on: place.view === view,
    pick: () => turnTo(view),
  });
  return h(Segment, { label: tr('View'), choices: [choice('office', tr('Office')), choice('runs', unseen === 0 ? tr('Runs') : `${tr('Runs')} · ${trCount('1 new', '{count} new', unseen)}`)] });
}

/**
 * @param {{
 *   agents: import('./agents-store.js').Agents,
 *   runs: import('./runs-store.js').Runs,
 *   turnTo: (view: View) => void,
 *   follow: (path: string) => void,
 *   sight: import('./agents-view.js').Sight,
 *   now: Date,
 * }} props
 */
export function AgentsPage({ agents, runs, turnTo, follow, sight, now }) {
  const [halted, setHalted] = useState(false);
  const listed = runs.state();
  const state = agents.state();
  const inOffice = listed.place.view === 'office';
  return [
    h(
      'div',
      { key: 'top', class: 'bar-top' },
      h('h1', { tabIndex: -1 }, tr('Agents')),
      h(Views, { place: listed.place, unseen: listed.unseen, turnTo }),
      inOffice ? h(OfficeTop, { state, calm: sight.calm, halted, setHalted }) : h(RunsFilters, { runs, state: listed }),
    ),
    inOffice
      ? h(OfficeView, { key: 'office', agents, state, sight, halted, now })
      : h(RunsView, { key: 'runs', runs, state: listed, follow, now }),
  ];
}
