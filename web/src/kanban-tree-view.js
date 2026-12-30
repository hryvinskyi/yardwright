// @ts-check
/**
 * Where the work of a run is on its machine, in the window of its item: the path, the way into the
 * person's editor, and the tree that is opened for them beside the run's own.
 */

import { SendButton } from './connection-view.js';
import { shortCommit } from './kanban-changes.js';
import { ToRun } from './kanban-claim-agents.js';
import { Unanswered, named } from './kanban-machine-view.js';
import { h, useLayoutEffect } from './preact.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./kanban-machine-answer.js').OpenedTree} OpenedTree */
/** @typedef {import('./kanban-tree-feed.js').TreesState} TreesState */
/** @typedef {import('./preact.js').ComponentChildren} Children */

/**
 * What a tree is shown with.
 * @typedef {object} Ways
 * @property {import('./files-way.js').FilesWay} way how the person opens what is on the machine
 * @property {(text: string, said: string) => void} copy
 * @property {() => void} look has the machine tell once more how the tree stands
 * @property {() => void} open has a tree made, or prepared once more
 * @property {() => void} close has it removed
 * @property {(looks: boolean) => void} looksAtFiles says that the person looks at this from now on, or no more
 * @property {boolean} isAsking whether the machine is asked now
 */

/** Where the person chooses the editor, and says which machine is another computer. */
const CHOICES = Object.freeze({ editor: '/ui/settings#settings-editor', machine: '/ui/settings#settings-machines' });

/** @param {{ words: string, run: () => void, disabled: boolean }} props */
const Do = ({ words, run, disabled }) => h(SendButton, { type: 'button', class: 'btn', onClick: run, disabled }, words);

/**
 * A tree that is there: where, what is to know of it, and the ways into it.
 * @param {{ path: string, ways: Ways, children: Children, acts?: Children }} props
 */
const Tree = ({ path, ways: { way: { chosen, editor, command }, copy }, children, acts = null }) => h(
  'div',
  { class: 'files-on__tree' },
  h('p', { class: 'mono files-on__path' }, path),
  children,
  editor !== null || command === null ? null : h(
    'p',
    {},
    chosen === null ? tr('It is on another computer.') : tr('It is on another computer, and no link leads {chosen} there.', { chosen }),
    h(ToRun, { remedy: { words: tr('In a terminal:'), command } }),
  ),
  h(
    'div',
    { class: 'acts' },
    editor === null ? null : h('a', { class: 'btn btn--pri', href: editor.linkTo(path, null) }, tr('Open in {name}', { name: editor.name })),
    h('button', { type: 'button', class: 'btn', onClick: () => copy(path, tr('Path copied.')) }, tr('Copy path')),
    editor !== null || command === null ? null : h('button', { type: 'button', class: 'btn', onClick: () => copy(command, tr('Command copied.')) }, tr('Copy command')),
    acts,
    chosen === null ? h('a', { class: 'mini', href: CHOICES.editor }, tr('Choose your editor')) : null,
    chosen === null || command !== null ? null : h('a', { class: 'mini', href: CHOICES.machine }, tr('Not on this computer?')),
  ),
);

/** @param {{ why: string | null }} props */
const Why = ({ why }) => (why === null ? null : h('p', { class: 'files-on__why' }, why));

/**
 * What is said of the tree that is opened for the person, by how it stands.
 * @type {{ [S in OpenedTree['standing']]: (tree: Extract<OpenedTree, { standing: S }>, ways: Ways, head: string | null) => Children }}
 */
const OPENED = {
  none: ({ why }) => h('p', {}, why ?? tr('Its machine names no tree for its work now.')),
  closed: ({ why }, { open, isAsking }) => [
    h('p', {}, tr('Open the work to look at it and try it: a tree of its own at the last commit, prepared as for a run. The run goes on with its branch as ever.')),
    h(Why, { why }),
    h('div', { class: 'acts' }, h(Do, { words: tr('Open the work here'), run: open, disabled: isAsking })),
  ],
  opening: ({ path }) => [
    h('p', { class: 'mono files-on__path' }, path),
    h('p', { role: 'status' }, h('i', { class: 's s--working' }), tr('Making it, and preparing it with the project’s own commands. What they print is under Output.')),
  ],
  open: ({ path, at, isReady, holdsChanges, why }, ways, head) => h(Tree, {
    path,
    ways,
    acts: [
      isReady ? null : h(Do, { words: tr('Prepare it again'), run: ways.open, disabled: ways.isAsking }),
      holdsChanges
        ? h(Do, { words: tr('Look again'), run: ways.look, disabled: ways.isAsking })
        : h(Do, { words: tr('Remove it'), run: ways.close, disabled: ways.isAsking }),
    ],
    children: [
      h('p', {}, isReady
        ? trWith('Opened for you at {commit}, on no branch.', { commit: h('span', { class: 'mono' }, shortCommit(at)) })
        : trWith('Opened for you, but not ready, at {commit}, on no branch.', { commit: h('span', { class: 'mono' }, shortCommit(at)) })),
      head === null || head === at ? null : h('p', {}, trWith('What the run changed goes up to {commit}. To look at that, remove this tree and open it again.', { commit: h('span', { class: 'mono' }, shortCommit(head)) })),
      holdsChanges
        ? h('p', {}, tr('It holds changes that are nowhere else, so it cannot be removed from here. Commit them to a branch or undo them, and look again.'))
        : null,
      h(Why, { why }),
    ],
  }),
  closing: ({ path }) => [
    h('p', { class: 'mono files-on__path' }, path),
    h('p', { role: 'status' }, h('i', { class: 's s--working' }), tr('Removing it…')),
  ],
};

/** @template {OpenedTree['standing']} S @param {{ tree: Extract<OpenedTree, { standing: S }>, ways: Ways, head: string | null }} props */
function Opened({ tree, ways, head }) {
  /** @type {(tree: Extract<OpenedTree, { standing: S }>, ways: Ways, head: string | null) => Children} */
  const view = OPENED[/** @type {S} */ (tree.standing)];
  return view(tree, ways, head);
}

/**
 * Where the work of a run is, or why that is not told. The machine is asked while this is shown.
 * @param {{ id: string, run: string, host: string | null, head: string | null, state: TreesState, ways: Omit<Ways, 'isAsking'> }} props
 *   `head` is the last commit of what the run changed, where that was read
 */
export function FilesOn({ id, run, host, head, state: { status, says, trees }, ways }) {
  const { looksAtFiles } = ways;
  useLayoutEffect(() => {
    looksAtFiles(true);
    return () => looksAtFiles(false);
  }, []);
  const isKnown = status === 'reading' || status === 'shown' || status === 'unasked';
  const all = { ...ways, isAsking: status !== 'shown' };
  return h(
    'section',
    { id, class: 'files-on', 'aria-label': tr('Files on {host}', { host: named(host) }) },
    trees === null && isKnown ? h('p', { role: 'status' }, tr('Asking {host} where the files are…', { host: named(host) })) : null,
    isKnown ? null : h(Unanswered, { why: status, host, command: `yw run tree ${run}`, says }),
    trees === null || trees.own === null ? null : h(Tree, {
      path: trees.own,
      ways: all,
      children: h('p', {}, tr('The run works in this tree. Its agent meets what you change there.')),
    }),
    trees === null || (trees.own !== null && trees.opened.standing === 'none') ? null : h(Opened, { tree: trees.opened, ways: all, head }),
  );
}
