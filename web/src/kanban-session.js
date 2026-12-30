// @ts-check
/**
 * A run in the window of its item: where it stands, and what its agents did step by step and what its
 * person says to them, or what it changed, or what its programs printed.
 */

import { nameOn } from './agents-crew.js';
import { useConnection } from './connection-view.js';
import { backAskOf } from './kanban-back.js';
import { ChangesView, PLAINLY } from './kanban-changes-view.js';
import { contextWords } from './kanban-context.js';
import { tending } from './kanban-control.js';
import { Crew, StateMark, helperStateOf } from './kanban-crew.js';
import { canPickFindings } from './kanban-findings.js';
import { FindingsBar, usePicks } from './kanban-findings-view.js';
import { named } from './kanban-machine-view.js';
import { OutputView } from './kanban-output-view.js';
import { Anchor, Icon, Linked, RunLine, When } from './kanban-parts.js';
import { pathOf } from './kanban-paths.js';
import { plain } from './kanban-references.js';
import { reviewAskOf } from './kanban-review-request.js';
import { HeardElsewhere, NameIt, Names, NoSuchSession } from './kanban-run-sessions-view.js';
import { chosenOf, isWhereItWorks } from './kanban-run-sessions.js';
import { Views } from './kanban-run-views.js';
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
/** @typedef {import('./kanban-paths.js').RunPart} RunPart */
/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/**
 * What the window does beside the board.
 * @typedef {object} Desk
 * @property {ReturnType<typeof import('./files-way.js').filesWay>} wayTo
 * @property {(text: string, said: string) => void} copy
 * @property {import('./command-offer.js').FieldCommands['offer']} offerActions
 */

/** The part with the trees of the run, as the button that opens it names it. */
const FILES = 'kb-files-on';

/**
 * What the run took of what it may take, and how large the session chosen is, or the one its agent is in.
 * @param {{ run: import('./kanban-item.js').Run, chosen: import('./kanban-run-sessions.js').Chosen }} props
 */
function Spent({ run, chosen }) {
  const context = chosen.kind === 'one' ? contextWords(run, chosen.session) : contextWords(run);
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
 *   part: RunPart,
 *   desk: Desk,
 *   clock: () => Date,
 *   now: Date,
 * }} props
 */
export function RunPartView({ kanban, state, item, part, desk, clock, now }) {
  const folds = useRef(/** @type {Map<number, boolean>} */ (new Map()));
  const [view, setView] = useState(PLAINLY);
  const [withFiles, setWithFiles] = useState(false);
  const [advised, setAdvised] = useState(0);
  const [handed, setHanded] = useState(/** @type {string | null} */ (null));
  const isLive = useConnection().link === 'live';
  const { feed, control } = state;
  const run = item.runs.find((one) => one.run === part.run);
  const card = kanban.card(item.id);
  const claim = claimOfRun(card, part.run);
  const words = feed?.words ?? null;
  const picks = usePicks(run !== undefined && canPickFindings(run, words, claim));
  const back = h(Anchor, {
    link: { href: pathOf({ item: item.id, part: null }), outside: false },
    open: kanban.open,
    class: 'mini session__back',
    children: [h(Icon, { name: 'back' }), 'Back to the item'],
  });
  if (run === undefined) {
    return h('div', { class: 'session' }, h('div', { class: 'session__head' }, back), h(Instead, {
      title: 'There is no such run of this item',
      text: h('span', {}, h('span', { class: 'mono' }, part.run), ' may have worked on another one.'),
    }));
  }
  const tended = tending(control, run);
  const working = hasAgentAtWork(run.standing, tended) && run.ended === null;
  const chosen = chosenOf(run, part);
  // The steps of a session that the agent has left tell nothing of what it does now.
  const isHere = isWhereItWorks(run, chosen);
  const helper = part.helper === null ? null : feed?.helpers.find((one) => one.helper === part.helper) ?? null;
  const onCard = card?.run ?? null;
  // What was read is the latest only while the run told nothing since.
  const { value: read, told } = state.changes;
  const host = run.machine?.host ?? null;
  const head = read?.head ?? null;
  const tree = treeAt(state.trees.trees, head);
  const way = desk.wayTo(run.machine?.id ?? null);
  /** @param {Partial<typeof view>} change */
  const lay = (change) => setView((before) => ({ ...before, ...change }));
  const files = read !== null && told === feed?.changed ? read.tally.files : (onCard?.run === run.run ? onCard.changed?.files ?? null : null);
  const writable = state.board?.writable === true;
  const canSay = part.helper === null && part.shows === undefined && feed?.isRead === true && writable;
  const canTell = canSay && isHere;
  const isHeardElsewhere = canSay && chosen.kind === 'one' && !isHere && (feed.words !== null || roomToSay(run, claim) === 'write');
  const isAdvised = canTell && feed.words === null && !kanban.progress('tell', item.id, run.run).sending
    && isNewSessionAdvised(run, roomToSay(run, claim));
  const review = canTell ? reviewAskOf(run, words, claim) : null;
  const goingBack = canSay ? backAskOf(run, words, claim) : null;
  const askReview = () => kanban.ask('ask-review', item.id, run.run);
  /** What is shown of a run of the viewer. @type {Readonly<Record<'steps' | NonNullable<RunPart['shows']>, () => Children>>} */
  const views = {
    steps: () => (chosen.kind === 'unknown' ? h(NoSuchSession, { kanban, item: item.id, run, number: chosen.number }) : [
      h(Steps, {
        key: `${part.run} ${part.session ?? ''} ${part.helper ?? ''}`,
        kanban,
        item: item.id,
        run,
        part,
        feed: feed ?? NOT_READ,
        control,
        live: isLive && !state.isOver && feed?.status !== 'failed',
        working: working && isHere,
        isHere,
        picks: canTell && canPickFindings(run, words, claim) ? picks : null,
        askReview: review?.kind === 'can' ? askReview : null,
        back: goingBack,
        folds: folds.current,
        clock,
        now,
      }),
      canTell ? [
        h(FindingsBar, { key: 'findings', kanban, item: item.id, run: run.run, words, picks, hand: setHanded }),
        h(Tell, {
          key: `tell ${part.run}`, kanban, item, run, tended, words, claim, now, control, advised, review, askReview, goingBack, steps: feed.steps, offerActions: desk.offerActions, handed, onTaken: () => setHanded(null),
        }),
      ] : null,
      isHeardElsewhere ? h(HeardElsewhere, { kanban, item: item.id, run }) : null,
    ]),
    changes: () => h(ChangesView, {
      kanban,
      item,
      run,
      feed: feed ?? NOT_READ,
      changes: state.changes,
      reviewers: state.reviewers,
      claim,
      writable,
      view,
      at: part.file ?? null,
      lay,
      desk: way.editor === null || tree.path === null ? null : { tree: tree.path, editor: way.editor },
      elsewhere: way.editor === null ? null : tree.elsewhere,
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
      h(Names, { run, chosen }),
      h(
        'p',
        { class: 'run__line' },
        helper === null ? h(RunLine, { run: run.standing, tended }) : [h(StateMark, { state: helperStateOf(helper, working) }), h('span', { class: 'faint' }, `Helper · ${helper.role}`)],
        h('span', { class: 'faint' }, h('span', { class: 'mono' }, run.run), ' · started ', h(When, { at: run.started, now }), run.ended === null ? null : [' · ended ', h(When, { at: run.ended, now })]),
      ),
      helper === null ? h(Spent, { run, chosen }) : null,
      isAdvised ? h(Advice, { begin: () => setAdvised((times) => times + 1) }) : null,
      run.mine ? h(
        'div',
        { class: 'session__ways' },
        h(Views, { kanban, item: item.id, part, files }),
        h(
          'button',
          { type: 'button', class: 'mini', 'aria-expanded': String(withFiles), 'aria-controls': FILES, onClick: () => setWithFiles(!withFiles) },
          `Files on ${named(host)}`,
        ),
        writable && part.helper === null && part.shows === undefined ? h(NameIt, { kanban, item: item.id, run, chosen }) : null,
      ) : null,
      run.mine && withFiles ? h(FilesOn, {
        key: run.run,
        id: FILES,
        run: run.run,
        host,
        head,
        state: state.trees,
        ways: { way, copy: desk.copy, look: kanban.findTrees, open: kanban.openTree, close: kanban.closeTree, looksAtFiles: kanban.looksAtFiles },
      }) : null,
      run.mine && feed !== null && part.shows === undefined ? h(Crew, { kanban, item: item.id, name: nameOn(state.board?.cards ?? [], { id: item.id, title: plain(item.title), ticket: item.ticket }), run, part, feed, working, now }) : null,
    ),
    run.mine ? views[part.shows ?? 'steps']() : h(Instead, {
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
