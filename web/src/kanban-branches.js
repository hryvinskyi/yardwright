// @ts-check
/**
 * The branches of an item's claim in its window: what each changes and how far it and its base went apart;
 * and at the one of the viewer's run how its pull request on GitHub went apart from the run, what can be done
 * about either, and which files conflict.
 */

import { withSignsShown } from './hidden-signs.js';
import { branchWays, canBringBaseIn, hasSomethingAtRun } from './kanban-branch-ways.js';
import { shortCommit } from './kanban-changes.js';
import { ConflictsView } from './kanban-conflicts-view.js';
import { driftOf } from './kanban-drift.js';
import { mayAsk } from './kanban-next-steps.js';
import { Anchor, Block } from './kanban-parts.js';
import { Theirs } from './kanban-start-parts.js';
import { ownRun } from './kanban-whose.js';
import { MoreMenu } from './more-menu.js';
import { h, useLayoutEffect } from './preact.js';
import { tr, trCount, trWith } from './translate.js';

/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-item.js').Branch} Branch */
/** @typedef {import('./kanban-cards.js').Card} Card */

/**
 * What a branch changes and where it stands to its base, in words.
 * @param {Branch} branch
 * @returns {string}
 */
export function branchWords({ paths, truncated, base, apart }) {
  const changes = truncated ? trCount('1 file or more', '{count} files or more', paths) : trCount('1 file', '{count} files', paths);
  if (apart === null) {
    return changes;
  }
  const shown = withSignsShown(base);
  const standing = apart.behind === 0
    ? tr('up to date with {base}', { base: shown })
    : trCount('1 commit behind {base}', '{count} commits behind {base}', apart.behind, { base: shown });
  return `${changes} · ${standing}`;
}

/** How many of the things to do are buttons of their own; the rest are in a menu. */
const IN_SIGHT = 2;

/**
 * What is said of a run that is still to go back: when it does that, or that it cannot.
 * @param {import('./kanban-drift.js').Drift} drift
 */
export function backWords({ target, head, withoutFiles }) {
  if (withoutFiles) {
    return tr('The run is still to go back to an earlier turn, whose files are from another state of its base. Have it go back without the files.');
  }
  if (head !== null) {
    return tr('The run is still to go back to an earlier turn, and cannot do that on top of this commit. Go on there by hand.');
  }
  return target === null
    ? tr('The run is still to go back to an earlier turn. It does that before anything else here.')
    : tr('The run is still to go back to an earlier turn. It does that only once its pull request has its old target again.');
}

/** @param {{ commit: string }} props */
const HeadCommit = ({ commit }) => h('span', { class: 'mono', title: commit }, shortCommit(commit));

/**
 * How the pull request of a run differs on GitHub from what the run knows of it.
 * @param {{ drift: import('./kanban-drift.js').Drift | null }} props
 */
const Drifted = ({ drift }) => (drift === null ? null : [
  drift.target === null ? null : h('p', { key: 'target', class: 'dim' }, trWith('Its pull request goes into {branch} now.', { branch: h('b', {}, h(Theirs, { text: drift.target })) })),
  drift.head === null
    ? null
    : h('p', { key: 'head', class: 'dim' }, drift.goesBack
      ? trWith('Its branch on GitHub is at {commit}.', { commit: h(HeadCommit, { commit: drift.head }) })
      : trWith('Its branch on GitHub is at {commit}, which the run did not push.', { commit: h(HeadCommit, { commit: drift.head }) })),
  drift.unpublished ? h('p', { key: 'left', class: 'dim' }, tr('The run keeps work that its pull request does not show.')) : null,
  drift.goesBack ? h('p', { key: 'back', class: 'dim' }, backWords(drift)) : null,
]);

/**
 * @typedef {object} BranchesProps
 * @property {import('./kanban-store.js').Kanban} kanban
 * @property {Item} item
 * @property {Card | null} card
 * @property {import('./kanban-control.js').Known} control
 * @property {import('./kanban-state.js').KanbanState['conflicts']} conflicts
 * @property {boolean} writable
 * @property {(text: string, said: string) => void} copy
 */

/**
 * What can be done at the branch of the viewer's run, and the files that conflict once they asked.
 * @param {BranchesProps & { run: import('./kanban-cards.js').RunTag, card: Card, branch: Branch | null }} props
 */
function AtRun({ kanban, item, card, control, conflicts, copy, run, branch }) {
  const ways = branchWays(item, card, control);
  const isShown = conflicts.run === run.run;
  const mayShow = ways.some((way) => 'shows' in way);
  const look = () => kanban.conflicts.look(run.run);
  useLayoutEffect(() => () => kanban.conflicts.leave(), []);
  useLayoutEffect(() => {
    if (isShown && !mayShow) {
      kanban.conflicts.leave();
    }
  }, [isShown, mayShow]);
  const acts = ways.map((way) => ({
    label: way.label,
    expands: 'shows' in way ? isShown : null,
    run: () => {
      if ('request' in way) {
        kanban.ask(way.request, item.id, run.run);
      } else if (isShown) {
        kanban.conflicts.leave();
      } else {
        look();
      }
    },
  }));
  return [
    h(Drifted, { key: 'drift', drift: driftOf(item, run.run) }),
    acts.length === 0 ? null : h(
      'div',
      { key: 'acts', class: 'acts' },
      acts.slice(0, IN_SIGHT).map((act) => h('button', {
        key: act.label,
        type: 'button',
        class: 'mini',
        'aria-expanded': act.expands === null ? undefined : String(act.expands),
        onClick: act.run,
      }, act.label)),
      h(MoreMenu, { key: 'more', label: tr('More for the branch'), entries: acts.slice(IN_SIGHT).map((act) => ({ label: act.label, run: act.run })) }),
    ),
    !isShown || !mayShow ? null : h(ConflictsView, {
      key: 'conflicts',
      run: run.run,
      host: run.machine?.host ?? null,
      told: conflicts,
      names: branch === null ? null : { branch: branch.branch.label, base: branch.base },
      waits: mayAsk(card, 'publish'),
      bring: canBringBaseIn(item, card, control) ? () => kanban.ask('bring-in-base', item.id, run.run) : null,
      look,
      copy,
    }),
  ];
}

/** @param {BranchesProps} props */
export function Branches(props) {
  const { kanban, item, card, control, writable } = props;
  const { branches } = item;
  const run = card === null ? null : ownRun(card);
  /** What was asked about one run is not asked on for the next. @param {Branch | null} branch */
  const atRun = (branch) => (writable && card !== null && run !== null
    ? h(AtRun, { ...props, key: run.run, card, run, branch })
    : null);
  const isRowed = branches.some(({ ofRun }) => ofRun);
  const isShownAtRun = writable && hasSomethingAtRun(item, card, control);
  if (branches.length === 0 && !isShownAtRun) {
    return null;
  }
  return h(Block, {
    title: tr('Branches'),
    children: [
      branches.length === 0
        ? h('p', { key: 'none', class: 'faint' }, tr('How far the branch of the run and its base went apart was not measured yet.'))
        : h('ul', { key: 'rows', class: 'rowlist' }, branches.map((one) => h(
          'li',
          { key: `${one.branch.main.href} ${one.branch.label}`, class: 'at-branch' },
          h(
            'div',
            { class: 'at-branch__line' },
            h('span', { class: 'br' }, h(Anchor, { link: one.branch.main, open: kanban.open, children: h(Theirs, { text: one.branch.label }) })),
            h('span', { class: 'r', title: one.apart === null ? undefined : trCount('1 commit that {base} does not have', '{count} commits that {base} does not have', one.apart.ahead, { base: withSignsShown(one.base) }) }, branchWords(one)),
          ),
          one.ofRun ? atRun(one) : null,
        ))),
      isRowed || !isShownAtRun ? null : h('div', { key: 'run', class: 'at-branch' }, atRun(null)),
    ],
  });
}
