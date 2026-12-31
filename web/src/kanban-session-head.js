// @ts-check
/**
 * What stands over a run in the window of its item: what it is about and where it stands, what it took, the
 * ways to its other views, to its files and to the sessions of its helpers.
 */

import { nameOn } from './agents-crew.js';
import { contextWords } from './kanban-context.js';
import { Crew, StateMark, helperStateOf } from './kanban-crew.js';
import { named } from './kanban-machine-view.js';
import { Anchor, Icon, Linked, RunLine, When } from './kanban-parts.js';
import { pathOf } from './kanban-paths.js';
import { plain } from './kanban-references.js';
import { NameIt, Names } from './kanban-run-sessions-view.js';
import { Views } from './kanban-run-views.js';
import { spendingWords } from './kanban-spending.js';
import { FilesOn } from './kanban-tree-view.js';
import { h, useState } from './preact.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./kanban-store.js').Kanban} Kanban */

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
    ...(context === null ? [] : [{ name: tr('Context'), words: context }]),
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
  tr('In a talk this long the agent can lose what was said first.'),
  ' ',
  h('button', { type: 'button', class: 'mini', onClick: begin }, tr('Start a new session')),
);

/** The way from a run back to its item. @param {{ kanban: Kanban, item: number }} props */
export const BackToItem = ({ kanban, item }) => h(Anchor, {
  link: { href: pathOf({ item, part: null }), outside: false },
  open: kanban.open,
  class: 'mini session__back',
  children: [h(Icon, { name: 'back' }), tr('Back to the item')],
});

/**
 * @param {{
 *   kanban: Kanban,
 *   state: import('./kanban-state.js').KanbanState,
 *   item: import('./kanban-item.js').Item,
 *   run: import('./kanban-item.js').Run,
 *   part: import('./kanban-paths.js').RunPart,
 *   chosen: import('./kanban-run-sessions.js').Chosen,
 *   helper: import('./kanban-steps.js').Helper | null,
 *   tended: import('./kanban-runs.js').Tended,
 *   working: boolean,
 *   head: string | null,
 *   files: number | null,
 *   newSession: (() => void) | null,
 *   desk: Pick<import('./kanban-session.js').Desk, 'wayTo' | 'copy'>,
 *   now: Date,
 * }} props `head` is the commit that what it changed was read at, `files` how many files that is, and
 *   `newSession` begins a session anew where that is worth it
 */
export function SessionHead({ kanban, state, item, run, part, chosen, helper, tended, working, head, files, newSession, desk, now }) {
  const [withFiles, setWithFiles] = useState(false);
  const { feed } = state;
  const host = run.machine?.host ?? null;
  const isOfRun = part.helper === null && part.shows === undefined;
  return h(
    'div',
    { class: 'session__head' },
    h(BackToItem, { kanban, item: item.id }),
    h('h2', { class: 'session__title', tabIndex: -1 }, helper === null ? h(Linked, { text: item.title, open: kanban.open }) : helper.title),
    h(Names, { run, chosen }),
    h(
      'p',
      { class: 'run__line' },
      helper === null ? h(RunLine, { run: run.standing, tended }) : [h(StateMark, { state: helperStateOf(helper, working) }), h('span', { class: 'faint' }, tr('Helper · {role}', { role: helper.role }))],
      h('span', { class: 'faint' }, h('span', { class: 'mono' }, run.run), ' · ', trWith('started {time}', { time: h(When, { at: run.started, now }) }), run.ended === null ? null : [' · ', trWith('ended {time}', { time: h(When, { at: run.ended, now }) })]),
    ),
    helper === null ? h(Spent, { run, chosen }) : null,
    newSession === null ? null : h(Advice, { begin: newSession }),
    run.mine ? h(
      'div',
      { class: 'session__ways' },
      h(Views, { kanban, item: item.id, part, files }),
      h(
        'button',
        { type: 'button', class: 'mini', 'aria-expanded': String(withFiles), 'aria-controls': FILES, onClick: () => setWithFiles(!withFiles) },
        tr('Files on {host}', { host: named(host) }),
      ),
      isOfRun && state.board?.writable === true ? h(NameIt, { kanban, item: item.id, run, chosen }) : null,
    ) : null,
    run.mine && withFiles ? h(FilesOn, {
      key: run.run,
      id: FILES,
      run: run.run,
      host,
      head,
      state: state.trees,
      ways: { way: desk.wayTo(run.machine?.id ?? null), copy: desk.copy, look: kanban.findTrees, open: kanban.openTree, close: kanban.closeTree, looksAtFiles: kanban.looksAtFiles },
    }) : null,
    run.mine && feed !== null && part.shows === undefined ? h(Crew, { kanban, item: item.id, name: nameOn(state.board?.cards ?? [], { id: item.id, title: plain(item.title), ticket: item.ticket }), run, part, feed, working, now }) : null,
  );
}
