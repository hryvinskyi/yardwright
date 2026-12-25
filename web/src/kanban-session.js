// @ts-check
/**
 * What a run did, in the window of its item: its agent and the helpers of it to go between, what of
 * their steps to show, the steps themselves with the newest at the end, and what the agent does now.
 * New steps never move what a person reads: the view goes along with them only while its end is in
 * sight, and says that there are more below otherwise.
 */

import { nameOn } from './agents-crew.js';
import { runningText } from './amount-text.js';
import { doingWords } from './kanban-doing.js';
import { doingNow, entriesOf, groupSizes, isNarrowed, seenOf } from './kanban-entries.js';
import { EntryView } from './kanban-entry-view.js';
import { tending } from './kanban-control.js';
import { pathOf } from './kanban-filter.js';
import { Anchor, Hidden, Icon, Linked, RunLine, When, plural } from './kanban-parts.js';
import { useReadingPlace } from './kanban-reading-place.js';
import { plain } from './kanban-references.js';
import { RunWhy } from './kanban-run-view.js';
import { hasAgentAtWork, isAtWork } from './kanban-runs.js';
import { Tell } from './kanban-tell.js';
import { h, useEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-entries.js').Group} Group */
/** @typedef {import('./kanban-entries.js').Entry} Entry */
/** @typedef {import('./kanban-entry-view.js').HelperState} HelperState */
/** @typedef {import('./kanban-feed.js').FeedState} FeedState */
/** @typedef {import('./kanban-filter.js').Session} Session */
/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-item.js').Run} Run */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/** How near the first step older ones are asked for, in pixels. */
const NEAR_START = 400;

/** How often the running clock is worded again, in milliseconds. */
const TICK_MS = 1000;

/** The groups to choose from, in their order. @type {readonly { group: Group, name: string }[]} */
const GROUPS = Object.freeze([
  { group: 'all', name: 'Everything' },
  { group: 'messages', name: 'Messages' },
  { group: 'commands', name: 'Commands' },
  { group: 'files', name: 'Files' },
  { group: 'helpers', name: 'Helpers' },
]);

/** @type {Readonly<Record<import('./kanban-steps.js').HelperEnd, HelperState>>} */
const ENDS = Object.freeze({
  done: { words: 'Done', atWork: false, bad: false },
  failed: { words: 'Failed', atWork: false, bad: true },
  stopped: { words: 'Stopped', atWork: false, bad: false },
});

/** @param {import('./kanban-steps.js').HelperEnd | null} end @param {boolean} working whether an agent of the run is @returns {HelperState} */
function helperStateOf(end, working) {
  if (end !== null) {
    return ENDS[end];
  }
  return working ? { words: 'At work', atWork: true, bad: false } : { words: 'Did not finish', atWork: false, bad: false };
}

/** @param {{ state: HelperState }} props */
const StateMark = ({ state: { words, atWork, bad } }) => h(
  'span',
  { class: `state${bad ? ' is-bad' : ''}` },
  atWork ? h('i', { class: 's s--working' }) : null,
  words,
);

/**
 * The agents of the run, to go from one to another.
 * @param {{ kanban: Kanban, item: number, name: string, session: Session, feed: FeedState, working: boolean }} props
 */
function Crew({ kanban, item, name, session, feed, working }) {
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

/**
 * What of the steps to show.
 * @param {{
 *   sizes: ReadonlyMap<Group, number>,
 *   older: boolean,
 *   asked: import('./kanban-entries.js').Asked,
 *   ask: (asked: import('./kanban-entries.js').Asked) => void,
 * }} props
 */
const FeedFilters = ({ sizes, older, asked, ask }) => h(
  'div',
  { class: 'feedbar' },
  h(
    'div',
    { class: 'feedbar__pick', role: 'group', 'aria-label': 'Show' },
    GROUPS.filter(({ group }) => group === 'all' || group === asked.group || sizes.has(group)).map(({ group, name }) => h(
      'button',
      { key: group, type: 'button', 'aria-pressed': String(asked.group === group), onClick: () => ask({ ...asked, group }) },
      name,
      group === 'all' ? null : h('span', { class: 'k' }, `${sizes.get(group) ?? 0}${older ? '+' : ''}`),
    )),
  ),
  h('input', {
    class: 'input feedbar__find',
    type: 'search',
    placeholder: 'Find in the steps',
    'aria-label': 'Find in the steps',
    value: asked.find,
    onInput: (/** @type {Event} */ { currentTarget }) => {
      if (currentTarget instanceof HTMLInputElement) {
        ask({ ...asked, find: currentTarget.value });
      }
    },
  }),
);

/**
 * What the agent does now and for how long, on a clock of its own.
 * @param {{ doing: NonNullable<ReturnType<typeof doingNow>>, live: boolean, clock: () => Date }} props
 */
function NowLine({ doing: { on, since }, live, clock }) {
  const [, tick] = useState(0);
  useEffect(() => {
    const ticking = setInterval(() => tick((turn) => turn + 1), TICK_MS);
    return () => clearInterval(ticking);
  }, []);
  const { words, literal } = doingWords(on);
  return h(
    'p',
    { class: `nowline${live ? '' : ' is-off'}` },
    h('i', { 'aria-hidden': 'true' }),
    h('b', {}, live ? 'Now' : 'Last seen'),
    h('span', { class: `nowline__what${literal ? ' mono' : ''}` }, words),
    h('span', { class: 'nowline__time mono', 'aria-hidden': 'true' }, runningText(clock().getTime() - since.getTime())),
  );
}

/** What is said in place of the steps when there are none. @param {{ kanban: Kanban, run: Run, session: Session, feed: FeedState }} props */
function NoSteps({ kanban, run, session, feed }) {
  if (feed.status === 'reading') {
    return h('p', { class: 'dim', role: 'status' }, 'Reading the steps…');
  }
  if (feed.status === 'failed') {
    return h('div', { class: 'acts' }, h('p', {}, 'The steps could not be read.'), h('button', { type: 'button', class: 'btn', onClick: kanban.readNewSteps }, 'Read them again'));
  }
  if (feed.removed) {
    return h('p', { class: 'dim' }, 'The steps of this run are no longer on this server.');
  }
  if (feed.status === 'missing') {
    return h('p', { class: 'dim' }, 'The server has no such run of yours.');
  }
  if (session.helper !== null) {
    return h('p', { class: 'dim' }, 'Nothing is known of this helper.');
  }
  return h('p', { class: 'dim' }, isAtWork(run.standing) ? 'Nothing is written down yet. The first steps show up here by themselves.' : 'Its machine sent no steps of this run.');
}

/**
 * The entries `steps` make, made again only when the steps are others.
 * @param {FeedState['steps']} steps
 * @param {string | null} helper
 */
function useEntries(steps, helper) {
  const made = useRef(/** @type {{ of: FeedState['steps'], entries: readonly Entry[] } | null} */ (null));
  if (made.current?.of !== steps) {
    made.current = { of: steps, entries: entriesOf(steps, helper) };
  }
  return made.current.entries;
}

/**
 * The steps, what of them to show, and what the agent does now.
 * @param {{
 *   kanban: Kanban,
 *   item: number,
 *   run: Run,
 *   session: Session,
 *   feed: FeedState,
 *   control: import('./kanban-control.js').Known,
 *   live: boolean,
 *   working: boolean,
 *   folds: Map<number, boolean>,
 *   clock: () => Date,
 *   now: Date,
 * }} props
 */
function Steps({ kanban, item, run, session, feed, control, live, working, folds, clock, now }) {
  const [asked, setAsked] = useState(/** @type {import('./kanban-entries.js').Asked} */ ({ group: 'all', find: '' }));
  const entries = useEntries(feed.steps, session.helper);
  const seen = seenOf(entries, asked);
  const narrowed = isNarrowed(asked);
  const goesOn = feed.older && !feed.readingOlder && feed.status === 'shown';
  const { box, below, onScroll, toEnd, stay } = useReadingPlace(feed.steps.at(-1)?.seq ?? 0, (element) => {
    if (goesOn && !narrowed && element.clientHeight > 0 && element.scrollTop < NEAR_START) {
      kanban.readOlderSteps();
    }
  });

  const own = working && (session.helper === null || feed.helpers.some(({ helper, end }) => helper === session.helper && end === null));
  const doing = own ? doingNow(entries) : null;
  /** @type {import('./kanban-entry-view.js').Drawing} */
  const drawing = {
    now,
    working: own,
    waits: run.standing.state === 'waiting_for_answer',
    folds,
    onUnfold: stay,
    helperState: (end) => helperStateOf(end, working),
    linkTo: (helper) => ({ href: pathOf({ item, session: { run: session.run, helper } }), outside: false }),
    open: kanban.open,
  };

  return [
    entries.length < 4 && !feed.older ? null : h(FeedFilters, { sizes: groupSizes(entries), older: feed.older, asked, ask: setAsked }),
    h(
      'div',
      {
        ref: box,
        class: 'session__scroll',
        tabIndex: 0,
        role: 'region',
        'aria-label': 'Steps',
        onScroll,
      },
      h(
        'div',
        { class: 'session__in' },
        feed.older
          ? h(
            'div',
            { class: 'session__older' },
            narrowed && goesOn
              ? [`Only the last ${plural(feed.steps.length, 'step')} were looked through. `, h('button', { type: 'button', class: 'mini', onClick: kanban.readOlderSteps }, 'Look through older ones')]
              : 'Reading older steps…',
          )
          : null,
        entries.length === 0 ? h(NoSteps, { kanban, run, session, feed }) : null,
        entries.length > 0 && seen.length === 0 ? h('p', { class: 'dim', role: 'status' }, 'No step matches.') : null,
        seen.map(({ seq, at, what }) => h(EntryView, { key: seq, seq, at, what, drawing })),
        feed.full ? h('p', { class: 'entry entry--note' }, 'The run did more than is kept of one run. What came after this is only on its machine.') : null,
        session.helper === null ? h(RunWhy, { run, control }) : null,
      ),
    ),
    h(
      'div',
      { class: 'session__foot' },
      below ? h('button', { type: 'button', class: 'btn session__newest', onClick: toEnd }, 'New steps below') : null,
      feed.status === 'failed' && entries.length > 0
        ? h('p', { class: 'nowline', role: 'alert' }, h('span', { class: 'nowline__what' }, 'New steps could not be read. '), h('button', { type: 'button', class: 'mini', onClick: kanban.readNewSteps }, 'Read them again'))
        : null,
      doing === null ? null : h(NowLine, { doing, live, clock }),
    ),
  ];
}

/** @param {{ title: Children, text: Children }} props */
const Instead = ({ title, text }) => h('div', { class: 'notice-page' }, h('h2', { tabIndex: -1 }, title), h('p', {}, text));

/**
 * What a run of the item did, or why it is not shown.
 * @param {{
 *   kanban: Kanban,
 *   state: import('./kanban-store.js').KanbanState,
 *   item: Item,
 *   session: Session,
 *   clock: () => Date,
 *   now: Date,
 * }} props
 */
export function SessionView({ kanban, state, item, session, clock, now }) {
  const folds = useRef(/** @type {Map<number, boolean>} */ (new Map()));
  const run = item.runs.find((one) => one.run === session.run);
  const back = h(Anchor, {
    link: { href: pathOf({ item: item.id, session: null }), outside: false },
    open: kanban.open,
    class: 'mini session__back',
    children: [h(Icon, { name: 'back' }), 'Back to the item'],
  });
  if (run === undefined) {
    return h('div', { class: 'session' }, h('div', { class: 'session__head' }, back), h(Instead, {
      title: 'There is no such run of this item',
      text: h('span', {}, h('span', { class: 'mono' }, session.run), ' may have worked on another one.'),
    }));
  }
  const { feed, control } = state;
  const tended = tending(control, run);
  const working = hasAgentAtWork(run.standing, tended) && run.ended === null;
  const helper = session.helper === null ? null : feed?.helpers.find((one) => one.helper === session.helper) ?? null;
  return h(
    'div',
    { class: 'session' },
    h(
      'div',
      { class: 'session__head' },
      back,
      h('h2', { class: 'session__title', tabIndex: -1 }, helper === null ? h(Linked, { text: item.title, open: kanban.open }) : helper.title),
      h(
        'p',
        { class: 'run__line' },
        helper === null ? h(RunLine, { run: run.standing, tended }) : [h(StateMark, { state: helperStateOf(helper.end, working) }), h('span', { class: 'faint' }, `Helper · ${helper.role}`)],
        h('span', { class: 'faint' }, h('span', { class: 'mono' }, run.run), ' · started ', h(When, { at: run.started, now }), run.ended === null ? null : [' · ended ', h(When, { at: run.ended, now })]),
      ),
      run.mine && feed !== null ? h(Crew, { kanban, item: item.id, name: nameOn(state.board?.cards ?? [], { id: item.id, title: plain(item.title), ticket: item.ticket }), session, feed, working }) : null,
    ),
    run.mine
      ? [
        h(Steps, {
          key: `${session.run} ${session.helper ?? ''}`,
          kanban,
          item: item.id,
          run,
          session,
          feed: feed ?? NOT_READ,
          control,
          live: state.stream === 'live' && feed?.status !== 'failed',
          working,
          folds: folds.current,
          clock,
          now,
        }),
        session.helper === null && feed?.isRead === true && state.board?.writable === true
          ? h(Tell, { key: `tell ${session.run}`, kanban, item, run, words: feed.words, now })
          : null,
      ]
      : h(Instead, {
        title: `This run is ${run.holder.handle}’s`,
        text: 'What an agent did step by step is shown to the member who runs it, and to nobody else.',
      }),
  );
}

/** What is known of the steps before the first of them is asked for. @type {Readonly<FeedState>} */
const NOT_READ = Object.freeze({
  status: 'reading',
  isRead: false,
  steps: [],
  older: false,
  readingOlder: false,
  helpers: [],
  full: false,
  removed: false,
  words: null,
});
