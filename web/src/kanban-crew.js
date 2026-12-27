// @ts-check
/**
 * The agents of a run, to go from one to another: its own and the helpers that one started.
 */

import { pathOf } from './kanban-filter.js';
import { Anchor } from './kanban-parts.js';
import { h } from './preact.js';

/** @typedef {import('./kanban-entry-view.js').HelperState} HelperState */
/** @typedef {import('./kanban-feed.js').FeedState} FeedState */
/** @typedef {import('./kanban-filter.js').Session} Session */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/** @type {Readonly<Record<import('./kanban-steps.js').HelperEnd, HelperState>>} */
const ENDS = Object.freeze({
  done: { words: 'Done', atWork: false, bad: false },
  failed: { words: 'Failed', atWork: false, bad: true },
  stopped: { words: 'Stopped', atWork: false, bad: false },
});

/** @param {import('./kanban-steps.js').HelperEnd | null} end @param {boolean} working whether an agent of the run is @returns {HelperState} */
export function helperStateOf(end, working) {
  if (end !== null) {
    return ENDS[end];
  }
  return working ? { words: 'At work', atWork: true, bad: false } : { words: 'Did not finish', atWork: false, bad: false };
}

/** @param {{ state: HelperState }} props */
export const StateMark = ({ state: { words, atWork, bad } }) => h(
  'span',
  { class: `state${bad ? ' is-bad' : ''}` },
  atWork ? h('i', { class: 's s--working' }) : null,
  words,
);

/**
 * The agents of the run, to go from one to another.
 * @param {{ kanban: Kanban, item: number, name: string, session: Session, feed: FeedState, working: boolean }} props
 */
export function Crew({ kanban, item, name, session, feed, working }) {
  /** @param {string | null} helper @param {string} called @param {HelperState} state */
  const agent = (helper, called, state) => h(Anchor, {
    key: helper ?? '',
    link: { href: pathOf({ item, session: { run: session.run, helper } }), outside: false },
    open: kanban.open,
    ...(helper === session.helper ? { 'aria-current': /** @type {const} */ ('true') } : {}),
    children: [h('b', {}, called), h(StateMark, { state })],
  });
  return feed.helpers.length === 0
    ? null
    : h(
      'nav',
      { class: 'crew', 'aria-label': 'Agents of this run' },
      agent(null, name, { words: working ? 'At work' : 'Not at work', atWork: working, bad: false }),
      feed.helpers.map(({ helper, title, end }) => agent(helper, title, helperStateOf(end, working))),
    );
}
