// @ts-check
/**
 * What a run changed, in the window of its item: the files to go between, their lines, and the remarks
 * on lines, which go to the agent together as one message.
 */

import { byDirectory, filesLike, foldsWith, shortCommit } from './kanban-changes.js';
import { FileChange, TalkApart } from './kanban-changes-file.js';
import { Impact } from './kanban-impact-view.js';
import { Amount } from './kanban-parts.js';
import { RemarkBar } from './kanban-remark-bar.js';
import { RemarkView, shownOf } from './kanban-remark-view.js';
import { isOnLine, isOnStory, placeCalled, placeKey } from './kanban-remarks.js';
import { ReviewersLine, talkKey, unsettled } from './kanban-reviewers-view.js';
import { isTooLate, roomToSay } from './kanban-words.js';
import { h, useLayoutEffect, useMemo, useRef, useState } from './preact.js';
import { tr, trCount, trWith } from './translate.js';

/** @typedef {import('./kanban-changes.js').Changes} Changes */
/** @typedef {import('./kanban-item.js').Run} Run */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */
/** @typedef {import('./kanban-remarks.js').Remark} Remark */
/** @typedef {import('./kanban-reviewers.js').Talk} Talk */

/**
 * How a person reads the changes of a run, kept while its window is open: how the lines lie, and which
 * of the files are folded.
 * @typedef {import('./kanban-changes-file.js').Reading & { folds: ReadonlyMap<string, boolean> }} View
 */

/** @type {View} */
export const PLAINLY = Object.freeze({ split: false, wrap: true, spaces: false, folds: new Map() });

/** @type {readonly Talk[]} */
const NONE = Object.freeze([]);

/**
 * What reviewers said, by the file it is on.
 * @param {readonly Talk[]} talks
 * @returns {ReadonlyMap<string, readonly Talk[]>}
 */
function byFile(talks) {
  /** @type {Map<string, Talk[]>} */
  const files = new Map();
  for (const talk of talks) {
    files.set(talk.path, [...(files.get(talk.path) ?? []), talk]);
  }
  return files;
}

/**
 * The files, by their directories.
 * @param {{ files: Changes['files'], find: string, look: (find: string) => void, go: (path: string) => void, remarks: readonly Remark[], talks: ReadonlyMap<string, readonly Talk[]> }} props
 */
const Tree = ({ files, find, look, go, remarks, talks }) => h(
  'nav',
  { class: 'tree', 'aria-label': tr('Changed files') },
  h('input', {
    class: 'input',
    type: 'search',
    placeholder: tr('Find a file'),
    'aria-label': tr('Find a file'),
    value: find,
    onInput: (/** @type {Event} */ { currentTarget }) => {
      if (currentTarget instanceof HTMLInputElement) {
        look(currentTarget.value);
      }
    },
  }),
  files.length === 0 && find !== '' ? h('p', { class: 'dim', role: 'status' }, tr('No file matches.')) : null,
  [...byDirectory(files)].map(([directory, inside]) => h(
    'div',
    { key: directory },
    directory === '' ? null : h('p', { class: 'tree__dir' }, directory),
    h('ul', {}, inside.map(({ name, file }) => {
      const written = remarks.filter(isOnLine).filter(({ path }) => path === file.path).length;
      const said = unsettled(talks.get(file.path) ?? NONE).length;
      return h('li', { key: name }, h(
        'button',
        { type: 'button', onClick: () => go(file.path) },
        h('span', { class: 'tree__name' }, name),
        said === 0 ? null : h('span', { class: 'k k--said', title: trCount('1 open conversation of reviewers', '{count} open conversations of reviewers', said) }, said),
        written === 0 ? null : h('span', { class: 'k', title: trCount('1 remark', '{count} remarks', written) }, written),
        h(Amount, file),
      ));
    })),
  )),
);

/** What is said when there is nothing to show. @param {{ title: string, text: string, again?: (() => void) | null }} props */
const Instead = ({ title, text, again = null }) => h(
  'div',
  { class: 'notice-page' },
  h('h2', {}, title),
  h('p', {}, text),
  again === null ? null : h('button', { type: 'button', class: 'btn', onClick: again }, tr('Read them again')),
);

/** What is said until the changes are read. */
const Wait = () => h('p', { class: 'dim changes__wait', role: 'status' }, tr('Reading what changed…'));

/**
 * What a run changed, or why there is nothing to show.
 * @param {{
 *   kanban: Kanban,
 *   item: import('./kanban-item.js').Item,
 *   run: Run,
 *   feed: import('./kanban-feed.js').FeedState,
 *   changes: import('./kanban-changes-feed.js').Latest<Changes>,
 *   reviewers: import('./kanban-changes-feed.js').Latest<import('./kanban-reviewers.js').Reviewers>,
 *   claim: import('./kanban-whose.js').RunClaim,
 *   writable: boolean,
 *   view: View,
 *   lay: (change: Partial<View>) => void,
 *   at: string | null,
 *   desk: import('./kanban-changes-file.js').Desk | null,
 *   elsewhere: string | null,
 *   now: Date,
 * }} props `at` is the file to begin at, `desk` where the files are open to the person's editor, and
 *   `elsewhere` the commit of the person's tree when the files are not in it as they are here
 */
export function ChangesView({ changes: { status, value: changes }, ...props }) {
  const { kanban, run, feed } = props;
  if (changes !== null && feed.changed !== null) {
    return h(Read, { ...props, changes, status });
  }
  if (feed.changed !== null) {
    return status === 'failed'
      ? h(Instead, { title: tr('The changes could not be read'), text: tr('The server did not answer.'), again: kanban.readChanges })
      : h(Wait, {});
  }
  if (feed.status === 'reading') {
    return h(Wait, {});
  }
  if (feed.status === 'failed') {
    return h(Instead, { title: tr('The changes could not be read'), text: tr('The server did not answer.'), again: kanban.readNewSteps });
  }
  if (feed.status === 'missing') {
    return h(Instead, { title: tr('There is nothing to show'), text: tr('The server has no such run of yours.') });
  }
  return h(Instead, run.ended === null
    ? { title: tr('Nothing is committed yet'), text: tr('The files are here once the agent is done with a piece of its work. A machine whose yw is older does not send them.') }
    : { title: tr('Nothing is kept of what this run changed'), text: tr('It committed nothing, its machine did not send it, or it was removed with the steps of old runs.') });
}

/**
 * What is said of a file that was asked for and is not among those shown.
 * @param {{ path: string, unnamed: number }} props `unnamed` is how many changed files are not named
 */
const NotAmong = ({ path, unnamed }) => {
  const name = h('span', { class: 'mono' }, path);
  return h('p', { class: 'dim', role: 'status' }, unnamed === 0
    ? trWith('What the run committed leaves {path} as it was.', { path: name })
    : trWith('{path} is not among the files named here. It may be one of those that are not.', { path: name }));
};

/** @param {Omit<Parameters<typeof ChangesView>[0], 'changes'> & { changes: Changes, status: import('./kanban-changes-feed.js').Latest<Changes>['status'] }} props */
function Read({ kanban, item, run, feed, changes, reviewers, status, claim, writable, view, lay, at, desk, elsewhere: treeElsewhere, now }) {
  const [find, look] = useState('');
  const files = useRef(/** @type {HTMLDivElement | null} */ (null));
  const folds = useMemo(() => foldsWith(view.folds, changes.files), [view.folds, changes]);
  useLayoutEffect(() => {
    if (folds !== view.folds) {
      lay({ folds });
    }
  }, [folds]);
  const paths = useMemo(() => changes.files.map(({ path }) => path), [changes]);
  const talks = useMemo(() => byFile(reviewers.value?.talks ?? []), [reviewers.value]);
  const talksElsewhere = [...talks].flatMap(([path, some]) => (paths.includes(path) ? [] : some));
  /** @type {import('./kanban-changes-file.js').LineWriting} */
  const writing = {
    commit: changes.head,
    may: writable && !isTooLate(roomToSay(run, claim)),
    remarks: kanban.remarks.of(run.run),
    open: kanban.remarks.open(run.run),
    box: kanban.remarks,
    run: run.run,
    machine: run.machine?.id ?? null,
  };
  const seen = filesLike(changes.files, find);
  const written = shownOf(writing);
  const elsewhere = written.filter(isOnLine).filter(({ path }) => !paths.includes(path));
  const onStory = written.filter(isOnStory);
  const unnamed = changes.tally.files - changes.files.length;
  /** @param {string} path */
  const isFolded = (path) => folds.get(path) === true;
  const allFolded = paths.every(isFolded);
  /** @param {readonly string[]} some @param {boolean} folded */
  const fold = (some, folded) => lay({ folds: new Map([...folds, ...some.map((path) => /** @type {const} */ ([path, folded]))]) });
  /** @param {string} path */
  const idOf = (path) => `kb-file-${paths.indexOf(path)}`;
  /** @param {string} path */
  const go = (path) => {
    fold([path], false);
    const section = files.current?.querySelector(`#${idOf(path)}`);
    section?.scrollIntoView({ block: 'start' });
    section?.querySelector('button')?.focus({ preventScroll: true });
  };
  // The file asked for by its name now, or by the one it had before the run moved it.
  const asked = at === null ? null : (changes.files.find(({ path }) => path === at) ?? changes.files.find(({ from }) => from === at))?.path ?? null;
  // It can come with newer changes only. A person who did something here meanwhile is not taken to it.
  const isAwaited = useRef(false);
  useLayoutEffect(() => {
    isAwaited.current = at !== null;
  }, [at]);
  useLayoutEffect(() => {
    if (isAwaited.current && asked !== null) {
      isAwaited.current = false;
      go(asked);
    }
  }, [at, asked]);
  const begin = () => {
    isAwaited.current = false;
  };
  /** @param {'split' | 'wrap' | 'spaces'} name @param {string} label */
  const choice = (name, label) => h(
    'label',
    { class: 'check' },
    h('input', { type: 'checkbox', checked: view[name], onChange: () => lay({ [name]: !view[name] }) }),
    label,
  );

  return h(
    'div',
    { class: 'changes', onPointerDown: begin, onKeyDown: begin, onWheel: begin },
    h(
      'div',
      { class: 'changes__bar' },
      h('p', { role: 'status' }, trWith('{files} {amount} up to {commit}', {
        files: h('span', {}, trCount('1 file', '{count} files', changes.tally.files)),
        amount: h(Amount, changes.tally),
        commit: h('span', { class: 'mono' }, shortCommit(changes.head)),
      }), status === 'reading' ? ` · ${tr('reading newer ones…')}` : ''),
      status === 'failed' || feed.status === 'failed'
        ? h('button', { type: 'button', class: 'mini', onClick: feed.status === 'failed' ? kanban.readNewSteps : kanban.readChanges }, tr('Newer ones could not be read. Read them again'))
        : null,
      treeElsewhere === null ? null : h('p', { class: 'dim' }, trWith('The tree opened for you is at {commit}, so no file is opened from here.', { commit: h('span', { class: 'mono' }, shortCommit(treeElsewhere)) })),
      paths.length === 0 ? null : h(
        'div',
        { class: 'changes__opts' },
        choice('split', tr('Side by side')),
        choice('wrap', tr('Wrap lines')),
        choice('spaces', tr('Hide spaces')),
        h('button', { type: 'button', class: 'mini', onClick: () => fold(paths, !allFolded) }, allFolded ? tr('Open all') : tr('Fold all')),
      ),
    ),
    h(Tree, { files: seen, find, look, go, remarks: writing.remarks, talks }),
    h(
      'div',
      { ref: files, class: 'changes__files' },
      at === null || asked !== null || status !== 'shown' ? null : h(NotAmong, { path: at, unnamed }),
      h(Impact, { kanban, item, changes: changes.head }),
      h(ReviewersLine, { reviewers, again: kanban.readReviewers }),
      talksElsewhere.length === 0 ? null : h(
        'section',
        { class: 'dfile', 'aria-label': tr('Reviewers on other files') },
        h('p', { class: 'dfile__none' }, tr('Reviewers said this on files that the run does not change any more.')),
        talksElsewhere.map((talk) => h(TalkApart, { key: talkKey(talk), talk, writing, now })),
      ),
      elsewhere.length === 0 ? null : h(
        'section',
        { class: 'dfile', 'aria-label': tr('Remarks on other files') },
        h('p', { class: 'dfile__none' }, tr('These remarks are on files that the run does not change any more.')),
        elsewhere.map((remark) => h(RemarkView, { key: placeKey(remark), remark, writing, where: tr('{path}, line {line}', { path: remark.path, line: remark.line }) })),
      ),
      onStory.length === 0 ? null : h(
        'section',
        { class: 'dfile', 'aria-label': tr('Remarks on the story') },
        h('p', { class: 'dfile__none' }, tr('These remarks are on the story of the change. They go to the agent with the others.')),
        onStory.map((remark) => h(RemarkView, { key: placeKey(remark), remark, writing, where: placeCalled(remark) })),
      ),
      seen.map((file) => h(FileChange, {
        key: file.path, id: idOf(file.path), file, folded: isFolded(file.path), fold: () => fold([file.path], !isFolded(file.path)), reading: view, writing, talks: talks.get(file.path) ?? NONE, desk, now,
      })),
      changes.tally.files === 0 ? h('p', { class: 'dim' }, tr('What the run committed leaves every file as it was.')) : null,
      unnamed > 0 ? h('p', { class: 'dim' }, trCount('1 more file changed. Read the rest in the repository.', '{count} more files changed. Read the rest in the repository.', unnamed)) : null,
      writing.may && seen.length > 0 ? h('p', { class: 'faint changes__hint' }, tr('Press the number of a line to write a remark. From the keyboard: Tab into a file, arrows to the line, Enter.')) : null,
    ),
    h(RemarkBar, { kanban, item, run, words: feed.words, paths, claim, writable }),
  );
}
