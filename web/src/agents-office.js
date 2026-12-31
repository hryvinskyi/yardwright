// @ts-check
/**
 * The office of the agents as a picture: its rooms with how many are in each, the agents in them, and the
 * board on its wall. The list beside it says all of that in words.
 */

import { feedOf, helpersOf, wayOf } from './agents-steps.js';
import { COLUMNS } from './kanban-columns.js';
import { openStage } from './office-stage.js';
import { h, useEffect, useMemo, useRef } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./agents-store.js').AgentsState} AgentsState */
/** @typedef {import('./office-stage.js').Shown} Shown */

/** What the rooms of the office are called. @type {readonly { room: import('./office-plan.js').Room, name: string }[]} */
const ROOMS = Object.freeze([
  { room: 'working', name: tr('Working') },
  { room: 'checks', name: tr('Checks') },
  { room: 'review', name: tr('Review') },
  { room: 'needs_you', name: tr('Needs you') },
  { room: 'resting', name: tr('Resting') },
]);

/** The columns of the board that hang on the office's wall. */
const ON_THE_WALL = COLUMNS.filter(({ shelf }) => !shelf).slice(0, 5);

/** The colour of a person who holds nothing, so that the board does not say theirs. */
const SOME_COLOUR = 5;

/**
 * The agents as the office shows them, each with the one that reviews its work beside it.
 * @param {AgentsState} state
 * @returns {readonly Shown[]}
 */
const shownOf = ({ crew, feeds }) => crew.flatMap((agent) => {
  const { key, name, colour, place, wants, calls, reviewed, card, run } = agent;
  const title = `${card.ticket.label} ${card.title}`;
  const feed = feedOf(feeds, agent);
  const own = {
    key, name, colour, place, wants, calls, title, href: wayOf(agent), reviews: null,
    helpers: feed?.status === 'shown' ? helpersOf(feed).length : 0, checks: run?.standing.checks?.total ?? null,
  };
  const reader = {
    ...own, key: `${key} reviewer`, name: tr('reviewer'), title: tr('Reviews {title}', { title }), colour: 1 + ((colour + 2) % 6), reviews: key, helpers: 0,
  };
  return reviewed ? [own, reader] : [own];
});

/**
 * The office. Its element is the stage's own, so nothing else is drawn into it.
 * @param {{ state: AgentsState, moves: boolean, dark: boolean, pointed: string | null, point: (key: string | null) => void }} props
 */
export function Office({ state, moves, dark, pointed, point }) {
  const root = useRef(/** @type {HTMLDivElement | null} */ (null));
  const stage = useRef(/** @type {import('./office-stage.js').Stage | null} */ (null));
  const { board, crew, feeds } = state;
  const show = useMemo(() => ({
    crew: shownOf(state),
    rooms: ROOMS.map(({ room, name }) => ({ room, name, count: crew.filter(({ place }) => place === room).length })),
    board: ON_THE_WALL.map(({ id }) => board?.cards.filter(({ column }) => column === id).length ?? 0),
    viewer: board?.cards.find(({ claim }) => claim?.mine === true)?.claim?.holder.colour ?? SOME_COLOUR,
    moves,
  }), [board, crew, feeds, moves]);

  useEffect(() => {
    if (root.current === null) {
      return undefined;
    }
    const opened = openStage(root.current, { window, onPoint: point });
    stage.current = opened;
    return () => {
      stage.current = null;
      opened.close();
    };
  }, []);
  useEffect(() => stage.current?.repaint(), [dark]);
  useEffect(() => stage.current?.show(show), [show]);
  useEffect(() => stage.current?.point(pointed), [pointed]);
  return h('div', { class: 'office__stage', 'aria-hidden': 'true', ref: root });
}
