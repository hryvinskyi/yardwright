// @ts-check
/**
 * A run in the window of its item: where it stands, and either what its agents did step by step and what
 * its person says to them, or what it changed.
 */

import { nameOn } from './agents-crew.js';
import { ChangesView, PLAINLY } from './kanban-changes-view.js';
import { tending } from './kanban-control.js';
import { Crew, StateMark, helperStateOf } from './kanban-crew.js';
import { pathOf } from './kanban-filter.js';
import { Anchor, Icon, Linked, RunLine, When } from './kanban-parts.js';
import { plain } from './kanban-references.js';
import { hasAgentAtWork } from './kanban-runs.js';
import { Steps } from './kanban-session-steps.js';
import { spendingWords } from './kanban-spending.js';
import { Tell } from './kanban-tell.js';
import { h, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-feed.js').FeedState} FeedState */
/** @typedef {import('./kanban-filter.js').Session} Session */
/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/**
 * What of the run to show: the steps of its agents, or the files it changed.
 * @param {{ kanban: Kanban, item: number, session: Session, files: number | null }} props
 */
function Views({ kanban, item, session, files }) {
  const { run, helper, changes = false } = session;
  /** @param {Session} to @param {boolean} here @param {Children} children */
  const view = (to, here, children) => h(Anchor, {
    link: { href: pathOf({ item, session: to }), outside: false },
    open: kanban.open,
    ...(here ? { 'aria-current': /** @type {const} */ ('true') } : {}),
    children,
  });
  return h(
    'nav',
    { class: 'seg session__views', 'aria-label': 'What of the run to show' },
    view({ run, helper }, !changes, 'Steps'),
    view({ run, helper: null, changes: true }, changes, ['Changes ', files === null ? null : h('span', { class: 'k' }, files)]),
  );
}

/** What the run took of what it may take. @param {{ spending: import('./kanban-spending.js').Spending }} props */
const Spent = ({ spending }) => h(
  'dl',
  { class: 'session__spent' },
  spendingWords(spending).map(({ name, words }) => h('div', { key: name }, h('dt', {}, name), h('dd', {}, words))),
);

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
  const [view, setView] = useState(PLAINLY);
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
  const onCard = kanban.card(item.id)?.run ?? null;
  // What was read is the latest only while the run told nothing since.
  const { value: read, told } = state.changes;
  const files = read !== null && told === feed?.changed ? read.tally.files : (onCard?.run === run.run ? onCard.changed?.files ?? null : null);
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
      helper === null && run.spending !== null ? h(Spent, { spending: run.spending }) : null,
      run.mine ? h(Views, { kanban, item: item.id, session, files }) : null,
      run.mine && feed !== null && session.changes !== true ? h(Crew, { kanban, item: item.id, name: nameOn(state.board?.cards ?? [], { id: item.id, title: plain(item.title), ticket: item.ticket }), session, feed, working }) : null,
    ),
    run.mine && session.changes === true
      ? h(ChangesView, {
        kanban,
        item,
        run,
        feed: feed ?? NOT_READ,
        changes: state.changes,
        reviewers: state.reviewers,
        writable: state.board?.writable === true,
        view,
        at: session.file ?? null,
        lay: (change) => setView((before) => ({ ...before, ...change })),
        now,
      })
      : run.mine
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
  changed: null,
});
