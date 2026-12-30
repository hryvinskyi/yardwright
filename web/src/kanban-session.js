// @ts-check
/**
 * A run in the window of its item: where it stands, and what its agents did step by step and what its
 * person says to them, or what it changed, or what its programs printed.
 */

import { useConnection } from './connection-view.js';
import { backAskOf } from './kanban-back.js';
import { ChangesView, PLAINLY } from './kanban-changes-view.js';
import { tending } from './kanban-control.js';
import { canPickFindings } from './kanban-findings.js';
import { FindingsBar, usePicks } from './kanban-findings-view.js';
import { OutputView } from './kanban-output-view.js';
import { reviewAskOf } from './kanban-review-request.js';
import { HeardElsewhere, NoSuchSession } from './kanban-run-sessions-view.js';
import { chosenOf, isWhereItWorks } from './kanban-run-sessions.js';
import { hasAgentAtWork, isAtWork } from './kanban-runs.js';
import { BackToItem, SessionHead } from './kanban-session-head.js';
import { Steps } from './kanban-session-steps.js';
import { Tell } from './kanban-tell.js';
import { isNewSessionAdvised } from './kanban-tell-wish.js';
import { treeAt } from './kanban-tree-feed.js';
import { claimOfRun } from './kanban-whose.js';
import { roomToSay } from './kanban-words.js';
import { h, useRef, useState } from './preact.js';
import { tr, trWith } from './translate.js';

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

/** @param {{ title: Children, text: Children }} props */
const Instead = ({ title, text }) => h('div', { class: 'notice-page' }, h('h2', { tabIndex: -1 }, title), h('p', {}, text));

/**
 * What a run of the item did, or why it is not shown.
 * @param {{
 *   kanban: Kanban,
 *   state: import('./kanban-state.js').KanbanState,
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
  const [advised, setAdvised] = useState(0);
  const [handed, setHanded] = useState(/** @type {string | null} */ (null));
  const isLive = useConnection().link === 'live';
  const { feed, control } = state;
  const run = item.runs.find((one) => one.run === part.run);
  const card = kanban.card(item.id);
  const claim = claimOfRun(card, part.run);
  const words = feed?.words ?? null;
  const picks = usePicks(run !== undefined && canPickFindings(run, words, claim));
  if (run === undefined) {
    return h('div', { class: 'session' }, h('div', { class: 'session__head' }, h(BackToItem, { kanban, item: item.id })), h(Instead, {
      title: tr('There is no such run of this item'),
      text: h('span', {}, trWith('{run} may have worked on another one.', { run: h('span', { class: 'mono' }, part.run) })),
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
    h(SessionHead, {
      kanban,
      state,
      item,
      run,
      part,
      chosen,
      helper,
      tended,
      working,
      head,
      files,
      newSession: isAdvised ? () => setAdvised((times) => times + 1) : null,
      desk,
      now,
    }),
    run.mine ? views[part.shows ?? 'steps']() : h(Instead, {
      title: tr('This run is {handle}’s', { handle: run.holder.handle }),
      text: tr('What an agent did step by step is shown to the member who runs it, and to nobody else.'),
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
