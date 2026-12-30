// @ts-check
/**
 * Whose steps of a run to read: those of its own agent, all or of one session, or those of a helper that
 * it started.
 */

import { Anchor, When } from './kanban-parts.js';
import { pathOf } from './kanban-paths.js';
import { chosenOf, sessionRows } from './kanban-run-sessions.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-entry-view.js').HelperState} HelperState */
/** @typedef {import('./kanban-feed.js').FeedState} FeedState */
/** @typedef {import('./kanban-paths.js').RunPart} RunPart */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/** @type {Readonly<Record<import('./kanban-steps.js').HelperEnd, HelperState>>} */
const ENDS = Object.freeze({
  done: { words: tr('Done'), atWork: false, bad: false },
  failed: { words: tr('Failed'), atWork: false, bad: true },
  stopped: { words: tr('Stopped'), atWork: false, bad: false },
});

/**
 * How a helper stands, by what is told of it.
 * @param {Pick<import('./kanban-steps.js').Helper, 'end' | 'left'>} helper
 * @param {boolean} working whether an agent of the run is
 * @returns {HelperState}
 */
export function helperStateOf({ end, left }, working) {
  if (end !== null) {
    return ENDS[end];
  }
  return working && !left ? { words: tr('At work'), atWork: true, bad: false } : { words: tr('Did not finish'), atWork: false, bad: false };
}

/** @param {{ state: HelperState }} props */
export const StateMark = ({ state: { words, atWork, bad } }) => h(
  'span',
  { class: `state${bad ? ' is-bad' : ''}` },
  atWork ? h('i', { class: 's s--working' }) : null,
  words,
);

/**
 * Keeps the chosen link of a row that is wider than its window in sight, and scrolls nothing but the row.
 * @param {string} chosen what the link leads to and what it says
 * @param {boolean} isThere whether the link is in the row yet
 */
function useChosenInSight(chosen, isThere) {
  const row = useRef(/** @type {HTMLElement | null} */ (null));
  useLayoutEffect(() => {
    const box = row.current?.getBoundingClientRect();
    const link = row.current?.querySelector('[aria-current]')?.getBoundingClientRect();
    if (row.current !== null && box !== undefined && link !== undefined) {
      const before = link.left - box.left;
      row.current.scrollLeft += before < 0 ? before : Math.max(0, link.right - box.right);
    }
  }, [chosen, isThere]);
  return row;
}

/** @param {{ row: import('./kanban-run-sessions.js').SessionRow, now: Date }} props */
const SessionWords = ({ row: { title, says, state, began }, now }) => [
  h('b', {}, title),
  h(
    'span',
    { class: 'crew__of' },
    h('span', {}, says),
    state === null ? null : h(StateMark, { state }),
    began === null ? null : h(When, { at: began, now }),
  ),
];

/**
 * The sessions of the run and the helpers of the one chosen, to go from one to another; while it has one
 * session, its agent and its helpers.
 * @param {{
 *   kanban: Kanban,
 *   item: number,
 *   name: string,
 *   run: import('./kanban-item.js').Run,
 *   part: RunPart,
 *   feed: FeedState,
 *   working: boolean,
 *   now: Date,
 * }} props `working` whether an agent of the run is
 */
export function Crew({ kanban, item, name, run, part, feed, working, now }) {
  const rows = sessionRows(run, part, working);
  const helpers = chosenOf(run, part).kind === 'unknown' ? [] : feed.helpers;
  const row = useChosenInSight(`${pathOf({ item, part })} ${rows.find(({ on }) => on)?.title ?? ''}`, part.helper === null || helpers.some(({ helper }) => helper === part.helper));
  /** @param {RunPart} to @param {boolean} on @param {import('./kanban-parts.js').Children} children @param {string} [full] */
  const link = (to, on, children, full) => {
    const href = pathOf({ item, part: to });
    return h(Anchor, {
      key: href,
      link: { href, outside: false },
      open: kanban.open,
      ...(full === undefined ? {} : { title: full }),
      ...(on ? { 'aria-current': /** @type {const} */ ('true') } : {}),
      children,
    });
  };
  /** @param {string | null} helper @param {string} called @param {HelperState} state */
  const agent = (helper, called, state) => link({ ...part, helper }, helper === part.helper, [h('b', {}, called), h(StateMark, { state })]);
  if (rows.length === 0 && helpers.length === 0) {
    return null;
  }
  return h(
    'nav',
    { class: 'crew', ref: row, 'aria-label': rows.length === 0 ? tr('Agents of this run') : tr('Sessions and helpers of this run') },
    rows.length === 0
      ? agent(null, name, { words: working ? tr('At work') : tr('Not at work'), atWork: working, bad: false })
      : rows.map((one) => link(one.part, one.on, h(SessionWords, { row: one, now }), one.full)),
    helpers.map((one) => agent(one.helper, one.title, helperStateOf(one, working))),
  );
}
