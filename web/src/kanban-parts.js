// @ts-check
/**
 * The small pieces the board's views are built from: a link, a ticket, a person, an area, a text
 * with its references, a time, an icon, a tag, and closing a dialog by a press beside it. They print
 * what they are given and decide nothing.
 */

import { ageText } from './age-text.js';
import { clockText } from './clock-text.js';
import { isPlainClick } from './inspect-input.js';
import { spotAt } from './kanban-filter.js';
import { runFacts, runLabel } from './kanban-runs.js';
import { h, useRef } from './preact.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */

/** Opens the window of an item over the board. @typedef {(item: number, session?: import('./kanban-filter.js').Session | null) => void} Open */

/** The drawings of the icons, each a path in a 16 by 16 box. */
const ICONS = Object.freeze({
  more: 'M3.5 8h.01M8 8h.01M12.5 8h.01',
  chevron: 'M6 3.5 10.5 8 6 12.5',
  lock: 'M4.5 7V5.5a3.5 3.5 0 0 1 7 0V7M3.5 7h9v6.5h-9z',
  back: 'M10 3.5 5.5 8l4.5 4.5',
  eye: 'M1.8 8S4 4 8 4s6.2 4 6.2 4S12 12 8 12 1.8 8 1.8 8zM8 6.6a1.4 1.4 0 1 0 0 2.8 1.4 1.4 0 0 0 0-2.8',
  find: 'M7 3a4 4 0 1 1 0 8 4 4 0 0 1 0-8M10 10l3.2 3.2',
  pen: 'M3 13l.7-3L10.5 3.2l2.3 2.3L6 12.3zM9.3 4.5l2.2 2.2',
  shell: 'M3 4.5 6.5 8 3 11.5M8 12h5',
  think: 'M8 2.5a4 4 0 0 1 2.3 7.3V11H5.7V9.8A4 4 0 0 1 8 2.5M6.3 13.3h3.4',
  globe: 'M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11M2.5 8h11M8 2.5c3 3 3 8 0 11M8 2.5c-3 3-3 8 0 11',
  tool: 'M3 5h10v8H3zM6 5V3h4v2',
  check: 'M3.5 8.5 6.5 11.5 12.5 4.5',
  forward: 'M6 3.5 10.5 8 6 12.5',
  play: 'M5 3.5v9l7-4.5z',
  pause: 'M5.5 3.5v9M10.5 3.5v9',
  clip: 'M12.500 7.500 7.800 12.200a2.700 2.700 0 0 1-3.800-3.800l5-5a1.800 1.800 0 0 1 2.600 2.600l-4.800 4.700a.9.9 0 0 1-1.300-1.300l4.300-4.200',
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
 * A link: one that leads outside this service opens in a new tab, and one to the window of an item
 * opens it over the board, or is followed like any other where there is no board to open it over.
 * @param {{
 *   link: import('./kanban-references.js').Link,
 *   open: Open | null,
 *   class?: string,
 *   title?: string,
 *   'aria-current'?: 'true',
 *   children: Children,
 * }} props
 */
export function Anchor({ link, open, children, ...rest }) {
  const spot = spotAt(link.href);
  return h('a', {
    ...rest,
    href: link.href,
    ...(link.outside ? { target: '_blank', rel: 'noopener noreferrer' } : {}),
    onClick: (/** @type {MouseEvent} */ event) => {
      if (open !== null && spot !== null && isPlainClick(event)) {
        event.preventDefault();
        open(spot.item, spot.session);
      }
    },
  }, children);
}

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
  title: `${title} on ${out.name}`,
  'aria-label': `${title} on ${out.name}`,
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
 * A moment in the viewer's own zone; `age` adds how long ago it was.
 * @param {{ at: Date, now: Date, age?: boolean }} props
 */
export function When({ at, now, age = false }) {
  const ago = ageText(at, now);
  return h(
    'span',
    {},
    h('time', { dateTime: at.toISOString() }, clockText(at, now)),
    age ? h('span', { class: 'faint' }, ` · ${ago === 'just now' ? ago : `${ago} ago`}`) : null,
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
  return facts.length === 0 ? null : h('span', {}, facts.join(' · '));
}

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
  h(Hidden, { children: 'Priority ' }),
  `P${priority}`,
);

/**
 * `one` thing, or `n` of `many`.
 * @param {number} n
 * @param {string} one
 * @param {string} [many]
 * @returns {string}
 */
export const plural = (n, one, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/**
 * Whether a press on a dialog falls on what lies behind it, outside its box; one on its scrollbar
 * does not.
 * @param {MouseEvent} event
 * @returns {boolean}
 */
function isBeside({ target, currentTarget, button, clientX, clientY }) {
  if (target !== currentTarget || button !== 0 || !(target instanceof HTMLDialogElement)) {
    return false;
  }
  const { left, right, top, bottom } = target.getBoundingClientRect();
  return clientX < left || clientX > right || clientY < top || clientY > bottom;
}

/**
 * Closing a dialog by a press beside it, one that both begins and ends there, so selecting text
 * never does. It closes on the click that ends the press: gone any sooner, it would leave the click
 * of a tap to whatever lies under the finger.
 * @param {() => void} close
 * @returns {{ onPointerDown: (event: PointerEvent) => void, onClick: (event: MouseEvent) => void }} for the dialog
 */
export function useCloseBeside(close) {
  const began = useRef(false);
  return {
    onPointerDown: (event) => {
      began.current = isBeside(event);
    },
    onClick: (event) => {
      if (began.current && isBeside(event)) {
        close();
      }
      began.current = false;
    },
  };
}
