// @ts-check
/**
 * The page of the agents: the office where they work, and the same agents as a list, which says in
 * words all that the picture shows. It draws the state it is given; only whether the office moves,
 * and whom the pointer is on, is its own.
 */

import { labelOf, talliesOf } from './agents-crew.js';
import { COLUMNS } from './kanban-columns.js';
import { doingWords } from './kanban-doing.js';
import { doingNow, entriesOf } from './kanban-entries.js';
import { pathOf } from './kanban-filter.js';
import { Icon, Reference, StateLabel, When, Who } from './kanban-parts.js';
import { runFacts } from './kanban-runs.js';
import { PORTRAIT, drawPortrait } from './office-drawing.js';
import { paintsOf } from './office-pixels.js';
import { openStage } from './office-stage.js';
import { h, useEffect, useMemo, useRef, useState } from './preact.js';

/** @typedef {import('./agents-crew.js').Agent} Agent */
/** @typedef {import('./agents-store.js').Agents} Agents */
/** @typedef {import('./agents-store.js').AgentsState} AgentsState */
/** @typedef {import('./kanban-feed.js').FeedState} FeedState */
/** @typedef {import('./office-stage.js').Shown} Shown */

/**
 * How the page is seen: whether its person asked for less motion, and whether its colours are dark.
 * @typedef {{ calm: boolean, dark: boolean }} Sight
 */

/** What the rooms of the office are called. @type {readonly { room: import('./office-plan.js').Room, name: string }[]} */
const ROOMS = Object.freeze([
  { room: 'working', name: 'Working' },
  { room: 'checks', name: 'Checks' },
  { room: 'review', name: 'Review' },
  { room: 'needs_you', name: 'Needs you' },
  { room: 'resting', name: 'Resting' },
]);

/** The columns of the board that hang on the office's wall. */
const ON_THE_WALL = COLUMNS.filter(({ shelf }) => !shelf).slice(0, 5);

/** The colour of a person who holds nothing, so that the board does not say theirs. */
const SOME_COLOUR = 5;

/** What is known of the steps of an agent; nothing of one that is not the viewer's. @param {AgentsState['feeds']} feeds @param {Agent} agent */
const feedOf = (feeds, { run }) => (run === null ? undefined : feeds.get(run.run));

/** The helpers that an agent of the viewer has at work. @param {FeedState | undefined} feed */
const helpersOf = (feed) => feed?.helpers.filter(({ end }) => end === null) ?? [];

/** Where the name of an agent leads: to what it did, or to its item when that is another member's to know. @param {Agent} agent */
const wayOf = ({ item, mine, run }) => pathOf({ item, session: mine && run !== null ? { run: run.run, helper: null } : null });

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
    ...own, key: `${key} reviewer`, name: 'reviewer', title: `Reviews ${title}`, colour: 1 + ((colour + 2) % 6), reviews: key, helpers: 0,
  };
  return reviewed ? [own, reader] : [own];
});

/**
 * The office. Its element is the stage's own, so nothing else is drawn into it.
 * @param {{ state: AgentsState, moves: boolean, dark: boolean, pointed: string | null, point: (key: string | null) => void }} props
 */
function Office({ state, moves, dark, pointed, point }) {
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

/** A still picture of an agent. @param {{ agent: Agent, dark: boolean }} props */
function Portrait({ agent: { colour, place }, dark }) {
  const canvas = useRef(/** @type {HTMLCanvasElement | null} */ (null));
  useEffect(() => {
    const context = canvas.current?.getContext('2d') ?? null;
    if (canvas.current !== null && context !== null) {
      const style = getComputedStyle(canvas.current);
      context.clearRect(0, 0, PORTRAIT.width, PORTRAIT.height);
      drawPortrait(context, { colour, place }, paintsOf((name) => style.getPropertyValue(name)));
    }
  }, [colour, place, dark]);
  return h('canvas', { ref: canvas, class: 'agent__face', width: PORTRAIT.width, height: PORTRAIT.height, 'aria-hidden': 'true' });
}

/**
 * What an agent of the viewer does now, or did when it was last heard of.
 * @param {{ feed: FeedState, live: boolean }} props
 */
function DoesNow({ feed: { steps }, live }) {
  const doing = useMemo(() => doingNow(entriesOf(steps, null)), [steps]);
  if (doing === null) {
    return null;
  }
  const { words, literal } = doingWords(doing.on);
  return h('p', { class: `agent__now${literal ? ' mono' : ''}` }, live ? null : h('span', {}, 'Last seen '), words);
}

/**
 * @param {{ agent: Agent, feed: FeedState | undefined, live: boolean, dark: boolean, pointed: boolean, point: (key: string | null) => void, now: Date }} props
 *   `live` says whether the page follows the work
 */
function AgentRow({ agent, feed, live: followed, dark, pointed, point, now }) {
  const { key, name, item, mine, owner, card: { ticket, title }, run, started } = agent;
  const helpers = helpersOf(feed);
  const live = followed && feed?.status !== 'failed';
  return h(
    'li',
    { class: `agent${pointed ? ' is-pointed' : ''}`, onPointerEnter: () => point(key), onPointerLeave: () => point(null) },
    h(Portrait, { agent, dark }),
    h(
      'div',
      { class: 'agent__in' },
      h(
        'div',
        { class: 'agent__top' },
        h('a', { class: 'agent__name', href: wayOf(agent), onFocus: () => point(key), onBlur: () => point(null) }, name),
        h(StateLabel, { label: labelOf(agent) }),
      ),
      h('p', { class: 'agent__item' }, h(Reference, { named: ticket, open: null }), ' ', title),
      feed === undefined ? null : h(DoesNow, { feed, live }),
      h(
        'p',
        { class: 'agent__facts' },
        started === null ? null : h('span', {}, 'started ', h(When, { at: started, now, age: true })),
        (run === null ? [] : runFacts(run.standing)).map((fact) => h('span', { key: fact }, fact)),
        mine || owner === null ? null : h(Who, { person: owner }),
      ),
      run === null || helpers.length === 0
        ? null
        : h('ul', { class: 'agent__helpers', 'aria-label': `Helpers of ${name}` }, helpers.map(({ helper, title: task }) => h(
          'li',
          { key: helper },
          h('i', { class: `s s--${live ? 'working' : 'stale'}`, 'aria-hidden': 'true' }),
          h('a', { href: pathOf({ item, session: { run: run.run, helper } }) }, task),
        ))),
    ),
  );
}

const Nobody = () => h(
  'div',
  { class: 'agents__none' },
  h('h2', {}, 'Nobody works here yet'),
  h('p', { class: 'dim' }, 'Claim a ready item on the board and choose “My agents”. An agent named after the item takes a desk and starts.'),
  h('a', { class: 'btn', href: '/ui/kanban' }, 'To the board'),
  h('p', { class: 'faint' }, 'In a terminal: ', h('span', { class: 'mono' }, 'yw run start')),
);

/** What the page says when it does not follow the work. @param {{ state: AgentsState, agents: Agents, now: Date }} props */
function StandsStill({ state: { stream, failed, readAt }, agents, now }) {
  if (stream === 'live' && !failed) {
    return null;
  }
  return h(
    'p',
    { class: 'note office__note', role: 'status' },
    'The office stands still. ',
    readAt === null ? null : ['This is how it was at ', h(When, { at: readAt, now }), '. '],
    stream === 'reconnecting' ? 'Reconnecting…' : null,
    stream === 'live' ? h('button', { type: 'button', class: 'mini', onClick: () => agents.refresh() }, 'Read it again') : null,
  );
}

/**
 * @param {{ agents: Agents, state: AgentsState, sight: Sight, now: Date }} props
 */
export function AgentsView({ agents, state, sight: { calm, dark }, now }) {
  const [halted, setHalted] = useState(false);
  const [pointed, setPointed] = useState(/** @type {string | null} */ (null));
  const { board, crew, feeds, stream, failed } = state;
  const live = stream === 'live' && !failed;
  const { busy, waiting } = talliesOf(crew);
  const title = h('h1', { tabIndex: -1 }, 'Agents');
  if (board === null) {
    return [
      h('div', { class: 'bar-top' }, title),
      failed || stream === 'ended'
        ? h('p', { class: 'note', role: 'alert' }, 'The agents could not be read. ', stream === 'ended' ? null : h('button', { type: 'button', class: 'mini', onClick: () => agents.refresh() }, 'Read them again'))
        : h('p', { class: 'note', role: 'status' }, 'Looking who is here…'),
    ];
  }
  return [
    h(
      'div',
      { class: 'bar-top' },
      title,
      crew.length === 0 ? null : h('p', { class: 'dim agents__sum' }, `${busy} at work, ${waiting} waiting for you`),
      calm || !live
        ? null
        : h('button', { type: 'button', class: 'btn agents__halt', onClick: () => setHalted(!halted) }, h(Icon, { name: halted ? 'play' : 'pause' }), halted ? 'Play' : 'Pause'),
    ),
    h(
      'div',
      { class: 'agents' },
      h(
        'div',
        { class: 'office' },
        h(Office, { state, moves: live && !calm && !halted, dark, pointed, point: setPointed }),
        h(StandsStill, { state, agents, now }),
      ),
      crew.length === 0
        ? h(Nobody, {})
        : h('ul', { class: 'agents__list', 'aria-label': 'Agents' }, crew.map((agent) => h(AgentRow, {
          key: agent.key,
          agent,
          feed: feedOf(feeds, agent),
          live,
          dark,
          pointed: pointed === agent.key,
          point: setPointed,
          now,
        }))),
    ),
  ];
}
