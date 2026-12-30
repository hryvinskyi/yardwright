// @ts-check
/**
 * The small pieces the board's views are built from: a link, a ticket, a person, an area, a text
 * with its references or with its marks too, a time, an icon and a tag. They print what they are given
 * and decide nothing.
 */

import { ageText, isJustNow } from './age-text.js';
import { clockText } from './clock-text.js';
import { formatted } from './formatted.js';
import { drawn, linkClass } from './formatted-view.js';
import { isPlainClick } from './inspect-input.js';
import { spotAt } from './kanban-paths.js';
import { runFacts, runLabel } from './kanban-runs.js';
import { h, useMemo } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */

/** Opens the window of an item over the board. @typedef {(item: number, part?: import('./kanban-paths.js').RunPart | null) => void} Open */

/** The drawings of the icons, each a path in a 16 by 16 box. */
const ICONS = Object.freeze({
  more: 'M3.5 8h.01M8 8h.01M12.5 8h.01',
  chevron: 'M6 3.5 10.5 8 6 12.5',
  plus: 'M8 3.5v9M3.5 8h9',
  cross: 'M4.5 4.5l7 7M11.5 4.5l-7 7',
  up: 'M3.5 10 8 5.5 12.5 10',
  down: 'M3.5 6 8 10.5 12.5 6',
  turn: 'M5 13V3.5M2.5 6 5 3.5 7.500 6M11 3v9.5M8.500 10 11 12.500 13.500 10',
  lock: 'M4.5 7V5.5a3.5 3.5 0 0 1 7 0V7M3.5 7h9v6.5h-9z',
  back: 'M10 3.5 5.5 8l4.5 4.5',
  eye: 'M1.8 8S4 4 8 4s6.2 4 6.2 4S12 12 8 12 1.8 8 1.8 8zM8 6.6a1.4 1.4 0 1 0 0 2.8 1.4 1.4 0 0 0 0-2.8',
  find: 'M7 3a4 4 0 1 1 0 8 4 4 0 0 1 0-8M10 10l3.2 3.2',
  pen: 'M3 13l.7-3L10.5 3.2l2.3 2.3L6 12.3zM9.3 4.5l2.2 2.2',
  remark: 'M3 3.5h10v7H8L5 13v-2.5H3z',
  shell: 'M3 4.5 6.5 8 3 11.5M8 12h5',
  think: 'M8 2.5a4 4 0 0 1 2.3 7.3V11H5.7V9.8A4 4 0 0 1 8 2.5M6.3 13.3h3.4',
  globe: 'M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11M2.5 8h11M8 2.5c3 3 3 8 0 11M8 2.5c-3 3-3 8 0 11',
  tool: 'M3 5h10v8H3zM6 5V3h4v2',
  check: 'M3.5 8.5 6.5 11.5 12.5 4.5',
  forward: 'M6 3.5 10.5 8 6 12.5',
  play: 'M5 3.5v9l7-4.5z',
  pause: 'M5.5 3.5v9M10.5 3.5v9',
  clip: 'M12.500 7.500 7.800 12.200a2.700 2.700 0 0 1-3.800-3.800l5-5a1.800 1.800 0 0 1 2.600 2.600l-4.800 4.700a.9.9 0 0 1-1.300-1.300l4.300-4.200',
  bold: 'M5 3h3.8a2.4 2.4 0 0 1 0 4.8H5zM5 7.8h4.4a2.6 2.6 0 0 1 0 5.2H5z',
  italic: 'M7 3h5M4 13h5M9.5 3l-3 10',
  code: 'M5.5 4.5 2 8l3.5 3.5M10.5 4.5 14 8l-3.5 3.5',
  list: 'M6.5 4.5h7M6.5 8h7M6.5 11.5h7M3 4.5h.01M3 8h.01M3 11.5h.01',
  numbered: 'M7.5 4.5h6M7.5 11.5h6M2.5 3.5l1.2-.7v3.7M2.3 10.3a1.2 1.2 0 0 1 2.3.4c0 .9-2.3 1.6-2.3 2.6h2.4',
});

/** @typedef {keyof typeof ICONS} IconName */

/**
 * @param {{ name: IconName }} props
 */
export const Icon = ({ name }) => h(
  'svg',
  {
    class: 'icon',
    viewBox: '0 0 16 16',
    fill: 'none',
    stroke: 'currentColor',
    'stroke-width': name === 'more' ? 2.2 : 1.5,
    'stroke-linecap': 'round',
    'stroke-linejoin': 'round',
    'aria-hidden': 'true',
  },
  h('path', { d: ICONS[name] }),
);

/** Words only a screen reader says. @param {{ children: Children }} props */
export const Hidden = ({ children }) => h('span', { class: 'visually-hidden' }, children);

/**
 * A link: one that leads outside this service opens in a new tab, as does any that is to open `apart`,
 * and one to the window of an item opens it over the board, or is followed like any other where there is
 * no board to open it over.
 * @param {{
 *   link: import('./kanban-references.js').Link,
 *   open: Open | null,
 *   class?: string,
 *   title?: string,
 *   apart?: boolean,
 *   'aria-current'?: 'true',
 *   children: Children,
 * }} props
 */
export function Anchor({ link, open, apart = false, children, ...rest }) {
  const spot = spotAt(link.href);
  return h('a', {
    ...rest,
    href: link.href,
    ...(link.outside || apart ? { target: '_blank', rel: 'noopener noreferrer' } : {}),
    onClick: (/** @type {MouseEvent} */ event) => {
      if (open !== null && spot !== null && isPlainClick(event)) {
        event.preventDefault();
        open(spot.item, spot.part);
      }
    },
  }, children);
}

/** The way to sign in, which leads back to the page it is pressed on. @param {{ class?: string }} props */
export const SignIn = (props) => h('a', { ...props, href: '/ui/login', 'data-sign-in': '' }, tr('Sign in'));

/**
 * A ticket, a pull request or a branch by its short name, with the arrow to its page outside.
 * @param {{ named: import('./kanban-references.js').Named, open: Open | null }} props
 */
export const Reference = ({ named, open }) => h(
  'span',
  { class: 'ref' },
  h(Anchor, { link: named.main, open, title: named.title, children: named.label }),
  named.out === null ? null : h(Outside, { out: named.out, title: named.title }),
);

/**
 * The arrow to a page outside this service.
 * @param {{ out: { href: string, name: string }, title: string }} props
 */
export const Outside = ({ out, title }) => h('a', {
  class: 'ext',
  href: out.href,
  target: '_blank',
  rel: 'noopener noreferrer',
  title: tr('{title} on {name}', { title, name: out.name }),
  'aria-label': tr('{title} on {name}', { title, name: out.name }),
}, '↗');

/** @param {{ person: import('./kanban-references.js').Person }} props */
export const Avatar = ({ person }) => h(
  'span',
  { class: `av av--s pc-${person.colour}`, 'aria-hidden': 'true' },
  person.initials,
);

/** @param {{ person: import('./kanban-references.js').Person }} props */
export const Who = ({ person }) => h(
  'a',
  { class: 'who', href: person.href },
  h(Avatar, { person }),
  h('b', {}, person.handle),
);

/** @param {{ area: import('./kanban-references.js').Area }} props */
export const AreaTag = ({ area }) => h('a', { class: 'area', href: area.href, title: area.full }, area.label);

/** @param {{ text: import('./kanban-references.js').LinkedText, open: Open }} props */
export const Linked = ({ text, open }) => h(
  'span',
  {},
  text.map((piece) => (piece.link === null
    ? piece.text
    : h(Anchor, { link: piece.link, open, class: 'lnk', children: piece.text }))),
);

/**
 * The blocks of a formatted text; `found` is the text as the server linked it. With no board to open an
 * item over, every link opens apart, so that a form the text stands in is not lost.
 * @param {readonly import('./formatted.js').Block[]} blocks
 * @param {Open | null} open
 * @param {import('./kanban-references.js').LinkedText} [found]
 */
export const blocksOf = (blocks, open, found = []) => drawn(blocks, {
  node: (tag, attributes, children) => h(tag, attributes, ...children),
  link: (link, children) => h(Anchor, { link, open, apart: open === null, class: linkClass(link, children, found), children: [...children] }),
});

/**
 * A text somebody typed, with its marks drawn and its references as links.
 * @param {{ text: import('./kanban-references.js').LinkedText, open: Open | null, class?: string }} props
 */
export function Formatted({ text, open, class: kind = '' }) {
  const { blocks } = useMemo(() => formatted(text), [text]);
  return h('div', { class: `fmt ${kind}`.trimEnd() }, ...blocksOf(blocks, open, text));
}

/**
 * A moment in the viewer's own zone; `age` adds how long ago it was.
 * @param {{ at: Date, now: Date, age?: boolean }} props
 */
export function When({ at, now, age = false }) {
  const passed = ageText(at, now);
  return h(
    'span',
    {},
    h('time', { dateTime: at.toISOString() }, clockText(at, now)),
    age ? h('span', { class: 'faint' }, ` · ${isJustNow(at, now) ? passed : tr('{age} ago', { age: passed })}`) : null,
  );
}

/**
 * A titled part of a window.
 * @param {{ title: string, count?: string | null, action?: Children, children: Children }} props
 */
export const Block = ({ title, count = null, action = null, children }) => h(
  'section',
  { class: 'blk' },
  h(
    'div',
    { class: 'sec__head' },
    h('h3', { class: 'label' }, title),
    count === null ? null : h('span', { class: 'faint' }, count),
    action,
  ),
  children,
);

/** A state in words, as a dot with them or as a tag. @param {{ label: import('./kanban-runs.js').Label }} props */
export const StateLabel = ({ label: { words, drawn, tone } }) => (drawn === 'dot'
  ? h('span', { class: 'state' }, h('i', { class: `s s--${tone}` }), words)
  : h('span', { class: `tag${tone === 'plain' ? '' : ` tag--${tone}`}` }, words));

/** What is worth knowing beside the state of a managed run. @param {{ run: import('./kanban-runs.js').Standing }} props */
export function RunFacts({ run }) {
  const facts = runFacts(run);
  return facts.length === 0 ? null : h('span', { class: 'run__facts' }, facts.join(' · '));
}

/** How many lines are new and how many are gone, where any are. @param {{ added: number, removed: number }} props */
export const Amount = ({ added, removed }) => (added + removed === 0 ? null : h(
  'span',
  { class: 'stat' },
  h('ins', {}, h(Hidden, { children: `${tr('Lines added:')} ` }), h('span', { 'aria-hidden': 'true' }, '+'), added),
  ' ',
  h('del', {}, h(Hidden, { children: `${tr('Lines removed:')} ` }), h('span', { 'aria-hidden': 'true' }, '−'), removed),
));

/**
 * Where a managed run stands, and what is worth knowing beside it.
 * @param {{ run: import('./kanban-runs.js').Standing, tended: import('./kanban-runs.js').Tended }} props
 */
export const RunLine = ({ run, tended }) => [
  h(StateLabel, { label: runLabel(run, tended) }),
  h(RunFacts, { run }),
];

/** How soon an item should be done. @param {{ priority: number }} props */
export const Priority = ({ priority }) => h(
  'span',
  { class: `pri pri--${priority}` },
  h(Hidden, { children: `${tr('Priority')} ` }),
  `P${priority}`,
);
