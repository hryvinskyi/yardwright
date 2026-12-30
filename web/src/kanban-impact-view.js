// @ts-check
/**
 * What the branches of an item affect, as a section of its window and of the changes of a run: what
 * changed, who uses it and on what evidence, the tests, the other items at the same places, and what is
 * not known.
 */

import { plural } from './amount-text.js';
import { shortCommit } from './kanban-changes.js';
import { choosing, groupsOf, isWhole, shownRevision, sideOf } from './kanban-impact.js';
import { NO_IMPACT, openImpact } from './kanban-impact-feed.js';
import { evidenceOf, reasonsOf, scopeOf, spotText, summaryOf, testWords, userOf, wayOf } from './kanban-impact-words.js';
import { Anchor, Block, Hidden, Reference } from './kanban-parts.js';
import { h, useEffect, useMemo, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-parts.js').Open} Open */
/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-impact.js').BranchImpact} BranchImpact */
/** @typedef {import('./kanban-impact.js').Compared} Compared */
/** @typedef {import('./kanban-impact.js').Group} Group */
/** @typedef {import('./kanban-impact.js').Reached} Reached */
/** @typedef {import('./kanban-impact.js').Spot} Spot */
/** @typedef {import('./kanban-impact.js').Told} Told */

/** How many rows a list shows until the rest is asked for. */
const ROWS = 10;

/** @param {{ children: Children }} props */
const Commit = ({ children }) => h('span', { class: 'mono' }, children);

/** @param {{ children: Children }} props */
const Command = ({ children }) => h('p', {}, h('span', { class: 'mono impact__command' }, children));

/** Where something stands, as a link to its lines where they can be shown. @param {{ spot: Spot, open: Open }} props */
const Place = ({ spot, open }) => (spot.link === null
  ? h('span', { class: 'mono impact__place' }, spotText(spot))
  : h(Anchor, { link: spot.link, open, class: 'mono lnk impact__place', title: 'Open these lines', children: spotText(spot) }));

/** A list that shows its first rows, and the others once they are asked for. @param {{ rows: readonly Children[], name: string }} props */
function Rows({ rows, name }) {
  const [isAll, setAll] = useState(false);
  const rest = rows.length - ROWS;
  return [
    h('ul', { class: 'rowlist', 'aria-label': name }, isAll ? rows : rows.slice(0, ROWS)),
    rest <= 0 ? null : h('button', { type: 'button', class: 'mini impact__more', 'aria-expanded': isAll, onClick: () => setAll(!isAll) }, isAll ? 'Show fewer' : `Show ${rest} more`),
  ];
}

/** @param {{ title: string, rows: readonly Children[], isDoubtful?: boolean }} props */
const Part = ({ title, rows, isDoubtful = false }) => (rows.length === 0
  ? null
  : h('div', { class: 'impact__part' }, h('h5', {}, isDoubtful ? h('span', { class: 'tag tag--warn' }, title) : title, ' ', h('span', { class: 'faint' }, rows.length)), h(Rows, { rows, name: title })));

/** @param {{ reached: Reached, told: Compared, changed: string, isMixed: boolean, open: Open }} props */
const UseRow = ({ reached, told, changed, isMixed, open }) => {
  const { use, who } = reached;
  const definition = told.definitions[who];
  const user = definition && userOf(definition);
  return h(
    'li',
    { class: 'impact__use' },
    h(
      'div',
      { class: 'impact__line' },
      h('b', { class: user?.isName ? 'mono' : '' }, user?.words),
      h('span', { class: 'dim' }, wayOf(reached, changed)),
      use.broken ? h('span', { class: 'tag tag--bad' }, 'leads nowhere now') : null,
      isMixed && use.spot.repository === null ? h('span', { class: 'faint' }, use.side === 'before' ? 'before the change' : 'after the change') : null,
      h(Place, { spot: use.spot, open }),
    ),
    h('p', { class: 'impact__why' }, evidenceOf(use)),
  );
};

/** @param {{ test: import('./kanban-impact.js').Test, open: Open }} props */
const TestRow = ({ test, open }) => h(
  'li',
  { class: 'impact__use' },
  h(
    'div',
    { class: 'impact__line' },
    test.name === null ? h('span', {}, 'A test that the report does not name') : h('b', { class: 'mono' }, test.name),
    test.spot === null ? null : h(Place, { spot: test.spot, open }),
  ),
  h('p', { class: 'impact__why' }, testWords(test)),
);

/** What changed, in the line that stands for it. @param {{ group: Group }} props */
const ChangeName = ({ group: { change } }) => (change === null
  ? h('span', {}, 'Uses and tests that lead to none of the changes shown')
  : [
    h('b', { class: change.name === null ? '' : 'mono' }, change.name ?? change.detail ?? 'Something else'),
    h('span', { class: 'tag' }, change.words),
    change.before === null ? null : h('span', { class: 'faint' }, 'was ', h(Commit, { children: change.before })),
  ]);

/** How many uses and tests a change has. @param {{ group: Group, told: Compared }} props */
function Counted({ group: { change, proven, possible, tests }, told }) {
  const uses = proven.length + possible.length;
  const words = [
    ...(uses === 0 ? [] : [plural(uses, 'use')]),
    ...(possible.length === 0 ? [] : [`${possible.length} unproven`]),
    ...(tests.length === 0 ? [] : [plural(tests.length, 'test')]),
  ];
  if (words.length > 0) {
    return h('span', { class: 'r' }, words.join(', '));
  }
  return change?.name === null ? null : h('span', { class: 'r' }, isWhole(told) ? 'nothing uses it' : 'no use of it is known');
}

/** @param {{ group: Group, told: Compared, isFirst: boolean, isMixed: boolean, open: Open }} props */
function Changed({ group, told, isFirst, isMixed, open }) {
  const { change, proven, possible, tests } = group;
  const head = [h(ChangeName, { group }), h(Counted, { group, told })];
  const place = change === null || change.spot === null ? null : h(Place, { spot: change.spot, open });
  const detail = change === null || change.name === null || change.detail === null ? null : h('p', { class: 'dim' }, change.detail);
  if (proven.length + possible.length + tests.length === 0) {
    return h('li', { class: 'impact__change' }, h('div', { class: 'impact__line' }, head, place), detail);
  }
  /** @param {readonly Reached[]} some */
  const rows = (some) => some.map((reached, at) => h(UseRow, { key: at, reached, told, changed: change?.name ?? 'what changed', isMixed, open }));
  return h(
    'li',
    { class: 'impact__change' },
    h(
      'details',
      { open: isFirst },
      h('summary', {}, h('span', { class: 'impact__line' }, head)),
      h(
        'div',
        { class: 'impact__in' },
        place === null ? null : h('p', { class: 'dim' }, 'It stands at ', place),
        detail,
        h(Part, { title: 'Possible', rows: rows(possible), isDoubtful: true }),
        h(Part, { title: 'Proven', rows: rows(proven) }),
        h(Part, { title: 'Tests', rows: tests.map((test, at) => h(TestRow, { key: at, test, open })) }),
      ),
    ),
  );
}

/** The other live items at the same places. @param {{ others: Compared['others'], repository: string, open: Open }} props */
function Others({ others: { items, leftOut, notCompared }, repository, open }) {
  const rest = [
    ...(leftOut === 0 ? [] : [`${plural(leftOut, 'more item')} ${leftOut === 1 ? 'is' : 'are'} not named here.`]),
    ...(notCompared === 0 ? [] : [`Of ${plural(notCompared, 'more claim')} it is not known what ${notCompared === 1 ? 'it changes' : 'they change'}.`]),
  ];
  if (items.length + rest.length === 0) {
    return null;
  }
  return h(
    'div',
    { class: 'impact__part' },
    h('h5', {}, 'Other items at the same places'),
    items.length === 0 ? null : h(Rows, {
      name: 'Other items at the same places',
      rows: items.map((one) => h(
        'li',
        { key: `${one.item.label} ${one.branch}`, class: 'impact__use' },
        h(
          'div',
          { class: 'impact__line' },
          h(Reference, { named: one.item, open }),
          h('span', { class: 'br' }, one.branch),
          one.repository === null || one.repository === repository ? null : h('span', { class: 'faint' }, `in ${one.repository}`),
        ),
        h('p', { class: 'impact__why' }, [...reasonsOf(one.shared), ...(one.more === 0 ? [] : [plural(one.more, 'more place')])].join('; ')),
      )),
    }),
    rest.length === 0 ? null : h('p', { class: 'faint' }, rest.join(' ')),
  );
}

/** What the graph does not know, in one line that opens to all of it. @param {{ told: Compared, open: Open }} props */
function Unknown({ told: { gaps, gapsLeftOut, stopped, restricted }, open }) {
  const all = gaps.length + gapsLeftOut;
  return [
    stopped === null ? null : h('p', { class: 'faint' }, `The answer ended at ${stopped}.`),
    restricted ? h('p', { class: 'faint' }, 'Some code of the project is closed to you, and what is in it is not counted here.') : null,
    all === 0 ? null : h(
      'details',
      { class: 'more-facts' },
      h('summary', {}, `${plural(all, 'thing')} not known, so a use may be missing`),
      h(Rows, {
        name: 'What is not known',
        rows: gaps.map((gap, at) => h(
          'li',
          { key: at, class: 'impact__use' },
          h('div', { class: 'impact__line' }, h('span', {}, gap.words), gap.spot === null ? null : h(Place, { spot: gap.spot, open })),
          gap.detail === null ? null : h('p', { class: 'impact__why' }, gap.detail),
        )),
      }),
      gapsLeftOut === 0 ? null : h('p', { class: 'faint' }, `${plural(gapsLeftOut, 'more')} ${gapsLeftOut === 1 ? 'is' : 'are'} not listed.`),
    ),
  ];
}

/** @param {{ told: Compared, repository: string, open: Open }} props */
function Comparison({ told, repository, open }) {
  const groups = useMemo(() => groupsOf(told), [told]);
  const first = Math.max(0, groups.findIndex(({ possible }) => possible.length > 0));
  const isMixed = sideOf(told) === 'mixed';
  return [
    h('p', { class: 'impact__sum' }, summaryOf(told, repository)),
    h('p', { class: 'faint' }, 'Compared with ', h(Commit, { children: shortCommit(told.base) }), `. ${scopeOf(told, repository)}`),
    groups.length === 0 ? null : h('ul', { class: 'rowlist', 'aria-label': 'What changed' }, groups.map((group, at) => h(Changed, {
      key: at, group, told, isFirst: at === first, isMixed, open,
    }))),
    h(Others, { others: told.others, repository, open }),
    h(Unknown, { told, open }),
  ];
}

/**
 * What is said of a branch, by what is known of it.
 * @type {{ [K in Told['state']]: (props: { told: Extract<Told, { state: K }>, repository: string, open: Open }) => Children }}
 */
const TOLD = {
  unpublished: ({ told }) => [
    h('p', { class: 'dim' }, 'Nothing is published of this branch, so it is not known what it affects. Whoever holds the claim can publish it, and so can an admin:'),
    h(Command, { children: told.command }),
  ],
  no_base: ({ told }) => [
    h('p', { class: 'dim' }, told.base === null
      ? 'Its publication does not name the commit it is compared with, so it is not known what it changes.'
      : ['Nothing is published of ', h(Commit, { children: shortCommit(told.base) }), ', where the branch begins, so it is not known what it changes.']),
    told.command === null ? null : h('p', { class: 'dim' }, 'Whoever holds the claim can publish both, and so can an admin:'),
    told.command === null ? null : h(Command, { children: told.command }),
  ],
  stopped: ({ told }) => h('p', { class: 'dim' }, `The question ended at ${told.limit} before there was an answer. It can be asked again.`),
  compared: ({ told, repository, open }) => h(Comparison, { key: told.revision, told, repository, open }),
};

/** @template {Told['state']} K @param {K} state @param {{ told: Extract<Told, { state: K }>, repository: string, open: Open }} props */
const toldOf = (state, props) => TOLD[state](props);

/**
 * One branch: which of its published revisions is shown, and what is known of that.
 * @param {{ part: BranchImpact, choose: (revision: string) => void, changes: string | null, open: Open }} props `changes`
 *   is the commit whose changes are shown beside this
 */
function BranchPart({ part, choose, changes, open }) {
  const { repository, branch, revisions, told } = part;
  const shown = shownRevision(part);
  return h(
    'div',
    { class: 'impact__branch' },
    h(
      'div',
      { class: 'impact__line' },
      h('h4', {}, h('span', { class: 'br' }, h(Anchor, { link: branch.main, open, children: branch.label })), ' ', h('span', { class: 'faint' }, `in ${repository}`)),
      shown === null || revisions.length > 1 ? null : h('span', { class: 'faint' }, 'at ', h(Commit, { children: shortCommit(shown) })),
      revisions.length < 2 ? null : h(
        'div',
        { class: 'seg', role: 'group', 'aria-label': `Published revision of ${branch.label}` },
        revisions.map(({ revision, current }) => h(
          'button',
          { key: revision, type: 'button', class: 'mono', 'aria-pressed': revision === shown ? 'true' : 'false', onClick: () => choose(revision) },
          shortCommit(revision),
          current ? h('span', { class: 'faint' }, ' newest') : null,
        )),
      ),
    ),
    changes === null || shown === null || shown === changes
      ? null
      : h('p', { class: 'impact__of' }, 'This is of ', h(Commit, { children: shortCommit(shown) }), ', and the changes below are up to ', h(Commit, { children: shortCommit(changes) }), '.'),
    toldOf(told.state, { told, repository, open }),
  );
}

/** What the button of the section says, by how the last read went. */
const AGAIN = Object.freeze({ reading: 'Reading…', shown: 'Read again', failed: 'Try again' });

/** @typedef {{ kanban: import('./kanban-store.js').Kanban, item: Item, changes?: string | null }} Props */

/** @param {Props} props */
function Section({ kanban, item, changes = null }) {
  const [state, setState] = useState(NO_IMPACT);
  const root = useRef(/** @type {HTMLDivElement | null} */ (null));
  const feed = useMemo(() => openImpact({
    read: (revisions, signal) => kanban.readImpact(item.id, revisions, signal),
    onChange: setState,
  }), [kanban, item.id]);
  useEffect(() => {
    const sights = new window.IntersectionObserver((entries) => {
      if (entries.some(({ isIntersecting }) => isIntersecting)) {
        sights.disconnect();
        feed.start();
      }
    });
    if (root.current !== null) {
      sights.observe(root.current);
    }
    return () => {
      sights.disconnect();
      feed.stop();
    };
  }, [feed]);
  return h('div', { ref: root, class: 'impact' }, h(Shown, { state, feed, item, changes, open: kanban.open }));
}

/**
 * @param {{ state: import('./kanban-impact-feed.js').ImpactState, feed: import('./kanban-impact-feed.js').ImpactFeed, item: Item, changes: string | null, open: Open }} props
 */
function Shown({ state: { status, value }, feed, item, changes, open }) {
  if (value?.state === 'none' || (value === null && status === 'reading' && changes !== null)) {
    return null;
  }
  const ofRun = item.branches.find((one) => one.ofRun)?.branch.main.href;
  const all = value?.branches ?? [];
  const own = all.filter(({ branch }) => branch.main.href === ofRun);
  const parts = changes === null || own.length === 0 ? all : own;
  const again = h('button', { type: 'button', class: 'mini', onClick: feed.again }, AGAIN[status], h(Hidden, { children: ' what it affects' }));
  const body = [
    h('p', { role: 'status', class: status === 'failed' ? 'form-error' : 'faint impact__wait' }, status === 'failed'
      ? value === null ? 'What it affects could not be read.' : 'It could not be read. What was read before is still shown.'
      : value === null ? 'Reading what it affects…' : null),
    (value?.gone ?? []).map((revision) => h('p', { key: revision, class: 'dim' }, h(Commit, { children: shortCommit(revision) }), ' is not published any more, so the newest is shown.')),
    parts.map((part) => h(BranchPart, {
      key: `${part.repository} ${part.branch.label}`, part, changes, open, choose: (revision) => feed.choose(choosing(all, part, revision)),
    })),
  ];
  return changes === null
    ? h(Block, { title: 'What it affects', action: again, children: body })
    : h('details', { class: 'impact__folded' }, h('summary', {}, h('b', {}, 'What it affects'), ' ', h('span', { class: 'dim' }, sumOf(parts))), h('div', { class: 'blk' }, body, h('div', {}, again)));
}

/** What the folded section says of itself. @param {readonly BranchImpact[]} parts @returns {string} */
const sumOf = (parts) => parts.map(({ told, repository }) => (told.state === 'compared' ? summaryOf(told, repository) : 'It is not known yet.')).join(' ');

/**
 * What an item affects, while somebody holds it. Beside the changes of a run it is folded, and `changes` is
 * the commit that those are up to.
 * @param {Props} props
 */
export const Impact = (props) => (props.item.holding.kind === 'held' ? h(Section, { key: props.item.id, ...props }) : null);
