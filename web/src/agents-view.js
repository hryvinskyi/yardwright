// @ts-check
/**
 * The office where the agents work, and the same agents as a list, which says in words all that the
 * picture shows. It draws the state it is given; only whom the pointer is on is its own.
 */

import { labelOf, talliesOf, whyOf } from './agents-crew.js';
import { Office } from './agents-office.js';
import { feedOf, helpersOf, wayOf } from './agents-steps.js';
import { useConnection } from './connection-view.js';
import { doingWords } from './kanban-doing.js';
import { doingNow, entriesOf } from './kanban-entries.js';
import { Icon, Reference, StateLabel, When, Who } from './kanban-parts.js';
import { pathOf } from './kanban-paths.js';
import { runFacts } from './kanban-runs.js';
import { Nobody } from './nobody-works.js';
import { PORTRAIT, drawPortrait } from './office-drawing.js';
import { paintsOf } from './office-pixels.js';
import { pageColours } from './page-colours.js';
import { h, useEffect, useMemo, useRef, useState } from './preact.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./agents-crew.js').Agent} Agent */
/** @typedef {import('./agents-store.js').Agents} Agents */
/** @typedef {import('./agents-store.js').AgentsState} AgentsState */
/** @typedef {import('./kanban-feed.js').FeedState} FeedState */

/**
 * How the page is seen: whether its person asked for less motion, and whether its colours are dark.
 * @typedef {{ calm: boolean, dark: boolean }} Sight
 */

/** A still picture of an agent. @param {{ agent: Agent, dark: boolean }} props */
function Portrait({ agent: { colour, place }, dark }) {
  const canvas = useRef(/** @type {HTMLCanvasElement | null} */ (null));
  useEffect(() => {
    const context = canvas.current?.getContext('2d') ?? null;
    if (canvas.current !== null && context !== null) {
      context.clearRect(0, 0, PORTRAIT.width, PORTRAIT.height);
      drawPortrait(context, { colour, place }, paintsOf(pageColours(canvas.current)));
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
  return h('p', { class: `agent__now${literal ? ' mono' : ''}` }, live ? null : h('span', {}, `${tr('Last seen')} `), words);
}

/**
 * @param {{ agent: Agent, feed: FeedState | undefined, live: boolean, dark: boolean, pointed: boolean, point: (key: string | null) => void, now: Date }} props
 *   `live` says whether the page follows the work
 */
function AgentRow({ agent, feed, live: followed, dark, pointed, point, now }) {
  const { key, name, item, mine, owner, card: { ticket, title }, run, started } = agent;
  const helpers = helpersOf(feed);
  const why = whyOf(agent);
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
      why === null ? null : h('p', { class: 'agent__why' }, why),
      feed === undefined ? null : h(DoesNow, { feed, live }),
      h(
        'p',
        { class: 'agent__facts' },
        started === null ? null : h('span', {}, trWith('started {time}', { time: h(When, { at: started, now, age: true }) })),
        (run === null ? [] : runFacts(run.standing)).map((fact) => h('span', { key: fact }, fact)),
        mine || owner === null ? null : h(Who, { person: owner }),
      ),
      run === null || helpers.length === 0
        ? null
        : h('ul', { class: 'agent__helpers', 'aria-label': tr('Helpers of {name}', { name }) }, helpers.map(({ helper, title: task }) => h(
          'li',
          { key: helper },
          h('i', { class: `s s--${live ? 'working' : 'stale'}`, 'aria-hidden': 'true' }),
          h('a', { href: pathOf({ item, part: { run: run.run, helper } }) }, task),
        ))),
    ),
  );
}

/**
 * What stands beside the title of the page over the office: how many are here, and the button that halts
 * them.
 * @param {{ state: AgentsState, calm: boolean, halted: boolean, setHalted: (halted: boolean) => void }} props
 */
export function OfficeTop({ state: { board, crew, isOver }, calm, halted, setHalted }) {
  const isLive = useConnection().link === 'live' && !isOver;
  if (board === null) {
    return null;
  }
  const { busy, waiting } = talliesOf(crew);
  return [
    crew.length === 0 ? null : h('p', { class: 'dim agents__sum' }, tr('{busy} at work, {waiting} waiting for you', { busy, waiting })),
    calm || !isLive
      ? null
      : h('button', { type: 'button', class: 'btn agents__halt', onClick: () => setHalted(!halted) }, h(Icon, { name: halted ? 'play' : 'pause' }), halted ? tr('Play') : tr('Pause')),
  ];
}

/**
 * @param {{ agents: Agents, state: AgentsState, sight: Sight, halted: boolean, now: Date }} props
 */
export function OfficeView({ agents, state, sight: { calm, dark }, halted, now }) {
  const [pointed, setPointed] = useState(/** @type {string | null} */ (null));
  const { board, crew, feeds, isOver, failed } = state;
  const live = useConnection().link === 'live' && !isOver;
  if (board === null) {
    return failed || isOver
      ? h('p', { class: 'note', role: 'alert' }, tr('The agents could not be read.'), ' ', isOver ? null : h('button', { type: 'button', class: 'mini', onClick: () => agents.refresh() }, tr('Read them again')))
      : h('p', { class: 'note', role: 'status' }, tr('Looking who is here…'));
  }
  return h(
    'div',
    { class: 'agents' },
    h(
      'div',
      { class: 'office' },
      h(Office, { state, moves: live && !calm && !halted, dark, pointed, point: setPointed }),
    ),
    crew.length === 0
      ? h(Nobody, {})
      : h('ul', { class: 'agents__list', 'aria-label': tr('Agents') }, crew.map((agent) => h(AgentRow, {
        key: agent.key,
        agent,
        feed: feedOf(feeds, agent),
        live,
        dark,
        pointed: pointed === agent.key,
        point: setPointed,
        now,
      }))),
  );
}
