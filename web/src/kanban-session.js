// @ts-check
/**
 * A run in the window of its item: where it stands, and what its agents did step by step and what its
 * person says to them, or what it changed, or what its programs printed.
 */

import { nameOn } from './agents-crew.js';
import { ChangesView, PLAINLY } from './kanban-changes-view.js';
import { contextWords } from './kanban-context.js';
import { tending } from './kanban-control.js';
import { Crew, StateMark, helperStateOf } from './kanban-crew.js';
import { named } from './kanban-machine-view.js';
import { OutputView } from './kanban-output-view.js';
import { Anchor, Icon, Linked, RunLine, When } from './kanban-parts.js';
import { pathOf } from './kanban-paths.js';
import { plain } from './kanban-references.js';
import { hasAgentAtWork, isAtWork } from './kanban-runs.js';
import { Steps } from './kanban-session-steps.js';
import { spendingWords } from './kanban-spending.js';
import { Tell } from './kanban-tell.js';
import { isNewSessionAdvised } from './kanban-tell-wish.js';
import { treeAt } from './kanban-tree-feed.js';
import { FilesOn } from './kanban-tree-view.js';
import { claimOfRun } from './kanban-whose.js';
import { roomToSay } from './kanban-words.js';
import { h, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-feed.js').FeedState} FeedState */
/** @typedef {import('./kanban-paths.js').Session} Session */
/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/** What the window does beside the board. @typedef {{ editor: import('./editors.js').Editor | null, copy: (text: string, said: string) => void }} Desk */

/** The part with the trees of the run, as the button that opens it names it. */
const FILES = 'kb-files-on';

/**
 * What of the run to show: the steps of its agents, the files it changed, or what its programs printed.
 * @param {{ kanban: Kanban, item: number, session: Session, files: number | null }} props
 */
function Views({ kanban, item, session, files }) {
  const { run, helper, shows } = session;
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
    view({ run, helper }, shows === undefined, 'Steps'),
    view({ run, helper: null, shows: 'changes' }, shows === 'changes', ['Changes ', files === null ? null : h('span', { class: 'k' }, files)]),
    view({ run, helper: null, shows: 'output' }, shows === 'output', 'Output'),
  );
}

/**
 * What the run took of what it may take, and how large the session of its agent is.
 * @param {{ run: import('./kanban-item.js').Run }} props
 */
function Spent({ run }) {
  const context = contextWords(run);
  const told = [
    ...(run.spending === null ? [] : spendingWords(run.spending)),
    ...(context === null ? [] : [{ name: 'Context', words: context }]),
  ];
  return told.length === 0 ? null : h(
    'dl',
    { class: 'session__spent' },
    told.map(({ name, words }) => h('div', { key: name }, h('dt', {}, name), h('dd', {}, words))),
  );
}

/** Why a new session is worth it for a run whose talk is long, and the way to one. @param {{ begin: () => void }} props */
const Advice = ({ begin }) => h(
  'p',
  { class: 'hint session__advice' },
  'In a talk this long the agent can lose what was said first. ',
  h('button', { type: 'button', class: 'mini', onClick: begin }, 'Start a new session'),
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
 *   desk: Desk,
 *   clock: () => Date,
 *   now: Date,
 * }} props
 */
export function SessionView({ kanban, state, item, session, desk, clock, now }) {
  const folds = useRef(/** @type {Map<number, boolean>} */ (new Map()));
  const [view, setView] = useState(PLAINLY);
  const [withFiles, setWithFiles] = useState(false);
  const [advised, setAdvised] = useState(0);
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
  const card = kanban.card(item.id);
  const onCard = card?.run ?? null;
  const claim = claimOfRun(card, run.run);
  // What was read is the latest only while the run told nothing since.
  const { value: read, told } = state.changes;
  const host = run.machine?.host ?? null;
  const head = read?.head ?? null;
  const tree = treeAt(state.trees.trees, head);
  /** @param {Partial<typeof view>} change */
  const lay = (change) => setView((before) => ({ ...before, ...change }));
  const files = read !== null && told === feed?.changed ? read.tally.files : (onCard?.run === run.run ? onCard.changed?.files ?? null : null);
  const canTell = session.helper === null && session.shows === undefined && feed?.isRead === true && state.board?.writable === true;
  const isAdvised = canTell && feed.words === null && !kanban.progress('tell', item.id, run.run).sending
    && isNewSessionAdvised(run, roomToSay(run, claim));
  /** What is shown of a run of the viewer. @type {Readonly<Record<'steps' | NonNullable<Session['shows']>, () => Children>>} */
  const views = {
    steps: () => [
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
      canTell
        ? h(Tell, { key: `tell ${session.run}`, kanban, item, run, words: feed.words, claim, now, control, advised })
        : null,
    ],
    changes: () => h(ChangesView, {
      kanban,
      item,
      run,
      feed: feed ?? NOT_READ,
      changes: state.changes,
      reviewers: state.reviewers,
      claim,
      writable: state.board?.writable === true,
      view,
      at: session.file ?? null,
      lay,
      desk: desk.editor === null || tree.path === null ? null : { tree: tree.path, editor: desk.editor },
      elsewhere: desk.editor === null ? null : tree.elsewhere,
      now,
    }),
    output: () => h(OutputView, {
      kanban,
      item: item.id,
      run,
      isAtWork: isAtWork(run.standing),
      state: state.outputs,
      wrap: view.wrap,
      turnWrap: () => lay({ wrap: !view.wrap }),
      copy: desk.copy,
      now,
    }),
  };
  return h(
    'div',
    { class: 'session' },
    h(
      'div',
      { class: 'session__head' },
      back,
      h('h2', { class: 'session__title', tabIndex: -1 }, helper === null ? h(Linked, { text: item.title, open: kanban.open }) : helper.title),
      run.name === null ? null : h('p', { class: 'session__name' }, h('b', {}, run.name)),
      h(
        'p',
        { class: 'run__line' },
        helper === null ? h(RunLine, { run: run.standing, tended }) : [h(StateMark, { state: helperStateOf(helper.end, working) }), h('span', { class: 'faint' }, `Helper · ${helper.role}`)],
        h('span', { class: 'faint' }, h('span', { class: 'mono' }, run.run), ' · started ', h(When, { at: run.started, now }), run.ended === null ? null : [' · ended ', h(When, { at: run.ended, now })]),
      ),
      helper === null ? h(Spent, { run }) : null,
      isAdvised ? h(Advice, { begin: () => setAdvised((times) => times + 1) }) : null,
      run.mine ? h(
        'div',
        { class: 'session__ways' },
        h(Views, { kanban, item: item.id, session, files }),
        h(
          'button',
          { type: 'button', class: 'mini', 'aria-expanded': String(withFiles), 'aria-controls': FILES, onClick: () => setWithFiles(!withFiles) },
          `Files on ${named(host)}`,
        ),
      ) : null,
      run.mine && withFiles ? h(FilesOn, {
        key: run.run,
        id: FILES,
        run: run.run,
        host,
        head,
        state: state.trees,
        ways: { ...desk, look: kanban.findTrees, open: kanban.openTree, close: kanban.closeTree, looksAtFiles: kanban.looksAtFiles },
      }) : null,
      run.mine && feed !== null && session.shows === undefined ? h(Crew, { kanban, item: item.id, name: nameOn(state.board?.cards ?? [], { id: item.id, title: plain(item.title), ticket: item.ticket }), session, feed, working }) : null,
    ),
    run.mine ? views[session.shows ?? 'steps']() : h(Instead, {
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
