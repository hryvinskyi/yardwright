// @ts-check
/**
 * What a card of the board and a row of the list have in common: the title that opens its window,
 * what the card says of itself, what it is part of, the box that marks it, and the button of its menu.
 */

import { ageText } from './age-text.js';
import { isPlainClick } from './inspect-input.js';
import { addressOf } from './kanban-filter.js';
import { CardMenu } from './kanban-menu.js';
import { RUNS, placesIn } from './kanban-focus.js';
import { canBeMarked } from './kanban-marks.js';
import { decision, hasRun, reasonText, workLabel } from './kanban-card-work.js';
import { qaHold } from './kanban-qa.js';
import { orderLine, orderOn } from './kanban-orders.js';
import { Amount, Anchor, Avatar, Hidden, Icon, RunFacts, StateLabel } from './kanban-parts.js';
import { pullWords } from './kanban-pulls.js';
import { SILENT, UNDECIDED, stateLabel } from './kanban-runs.js';
import { h } from './preact.js';
import { tr, trCount, trList, trWith } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/** How many cards a column or a group shows at first, and how many more each press adds. */
export const PAGE = 20;

/**
 * The menu open, by the item it is about, the row of the list it belongs to, `''` when it belongs to
 * none, and the button it hangs from.
 * @typedef {{ id: number, row: string, kind: import('./kanban-menu.js').MenuKind, button: HTMLElement }} OpenMenu
 */

/**
 * What every card and row is drawn with.
 * @typedef {object} CardDrawing
 * @property {Kanban} kanban
 * @property {boolean} writable
 * @property {import('./kanban-control.js').Known} control
 * @property {number | null} opened the item whose window is open
 * @property {ReadonlySet<number>} marked the items marked to do one thing with
 * @property {OpenMenu | null} menu
 * @property {(menu: OpenMenu | null) => void} setMenu
 * @property {import('./kanban-menu.js').MenuActions} actions
 * @property {boolean} runDetails whether the cards say where a run stands and how much it changed
 * @property {Date} now
 */

/**
 * The pull request the work of a card stands in, and how many more there are.
 * @param {{ pulls: readonly import('./kanban-pulls.js').Pull[] }} props
 */
function Pulls({ pulls }) {
  const words = pullWords(pulls);
  if (words === null) {
    return null;
  }
  const { link, repository, number, state, others } = words;
  return h(
    'span',
    { class: 'card__pulls' },
    h(Anchor, {
      link,
      open: null,
      title: `${tr('Pull request {name}', { name: `${repository}${number}` })}, ${state}`,
      children: [
        h(Hidden, { children: tr('Pull request {name}', { name: repository }) }),
        number,
        link.outside ? h('span', { 'aria-hidden': 'true' }, ' ↗') : null,
        h(Hidden, { children: `, ${state}` }),
      ],
    }),
    others.length === 0
      ? null
      : h(
        'span',
        { title: others.join('\n') },
        h('span', { 'aria-hidden': 'true' }, `+${others.length}`),
        h(Hidden, { children: ` ${tr('and {others}', { others: trList(others) })}` }),
      ),
  );
}

/**
 * What a card says of itself, by what matters most where it stands. What one line says already is not
 * said again: that it is silent, that the viewer has to answer, what a person has to decide, or what the
 * last check came to.
 * @param {Pick<CardDrawing, 'control' | 'runDetails' | 'now'> & { card: Card }} props
 */
export function Meta({ card, control, runDetails, now }) {
  const { claim, done, run, qa } = card;
  const order = orderOn(card, control);
  const holder = claim?.holder ?? run?.runner?.holder ?? null;
  const work = hasRun(card) ? workLabel(card) : null;
  const asked = work === stateLabel('waiting_for_answer');
  const decided = work === UNDECIDED || qaHold(card) !== null ? decision(card) : null;
  const first = card.reasons.find((reason) => (decided === null
    ? !(asked && reason.kind === 'hold' && reason.question)
    : reason.kind === 'hold' && reason.hold === decided));
  const answers = asked && card.question;
  return [
    card.question ? h('span', { class: 'tag tag--warn' }, tr('Waits for your answer')) : null,
    claim?.silent === true ? h(StateLabel, { label: SILENT }) : null,
    work === null || work === SILENT || work === UNDECIDED || answers ? null : h(StateLabel, { label: work }),
    qa === null || qa.label === work ? null : h(StateLabel, { label: qa.label }),
    run === null || answers || !runDetails ? null : h(RunFacts, { run: run.standing }),
    run === null || !runDetails || run.changed === null || run.changed.files === 0 || answers ? null : h('span', {}, trCount('1 file', '{count} files', run.changed.files), ' ', h(Amount, run.changed)),
    h(Pulls, { pulls: card.pulls }),
    order === null ? null : h(StateLabel, { label: orderLine(order, control).label }),
    card.closedInTracker ? h('span', { class: 'tag tag--bad' }, tr('Closed in the tracker')) : null,
    first === undefined || card.question ? null : h('span', { class: 'card__why' }, tr('It {why}', { why: reasonText(first) })),
    card.subtasks === null ? null : h('span', {}, tr('{done} of {count} subtasks done', { done: card.subtasks.done, count: card.subtasks.of })),
    holder === null
      ? null
      : h('span', { class: 'card__who' }, h(Avatar, { person: holder }), holder.handle, claim === null ? null : ` · ${ageText(claim.since, now)}`),
    done === null
      ? null
      : h('span', { class: 'card__who' }, h(Avatar, { person: done.by }), done.by.handle, ` · ${ageText(done.at, now)}`),
  ];
}

/**
 * The title of a card, which stands for the card and opens its window.
 * @param {{
 *   card: Card,
 *   kanban: Kanban,
 *   row?: string,
 *   about: string,
 *   class: string,
 *   children: import('./kanban-parts.js').Children,
 * }} props `about` names the elements that say the rest of the card, by id
 */
export const TitleLink = ({ card, kanban, row, about, class: drawn, children }) => h('a', {
  class: drawn,
  href: addressOf({ ...kanban.state(), spot: { item: card.id, part: null } }),
  'data-card': card.id,
  'data-row': row,
  'aria-describedby': about,
  draggable: false,
  onClick: (/** @type {MouseEvent} */ event) => {
    if (isPlainClick(event)) {
      event.preventDefault();
      kanban.open(card.id);
    }
  },
}, children);

/**
 * What the item is part of, with the way to its window.
 * @param {{ parent: import('./kanban-cards.js').ParentTag | null, open: import('./kanban-parts.js').Open }} props
 */
export const PartOf = ({ parent, open }) => (parent === null
  ? null
  : h('span', { class: 'part-of' }, trWith('in {item}', { item: h(Anchor, { link: parent.ticket.main, open, title: parent.title, children: parent.ticket.label }) })));

/**
 * The menu that hangs from a card, or from this row of it; `null` when none does.
 * @param {Card} card
 * @param {string} row
 * @param {Pick<CardDrawing, 'menu' | 'opened'>} drawing
 * @returns {OpenMenu | null}
 */
export const menuOf = ({ id }, row, { menu, opened }) => (menu?.id === id && menu.row === row && opened === null ? menu : null);

/**
 * The box that marks a card, for a member who may change something. Pressed with Shift it marks the cards
 * from the last one marked to this one, when both stand in one column or in the list.
 * @param {CardDrawing & { card: Card, row?: string }} props
 */
export const MarkBox = ({ card, row = '', kanban, writable, marked }) => (!writable || !canBeMarked(card) ? null : h('input', {
  type: 'checkbox',
  class: 'card__mark',
  'aria-label': tr('Mark {label}', { label: card.ticket.label }),
  checked: marked.has(card.id),
  // Shift held with a press selects the text up to it.
  onMouseDown: (/** @type {MouseEvent} */ event) => {
    if (event.shiftKey) {
      event.preventDefault();
    }
  },
  onClick: (/** @type {MouseEvent} */ event) => {
    const { currentTarget: box, shiftKey } = event;
    const run = box instanceof HTMLElement ? box.closest(RUNS) : null;
    const place = { key: row || String(card.id), id: card.id };
    if (box instanceof HTMLElement) {
      box.focus();
    }
    if (shiftKey && run !== null) {
      kanban.markTo(placesIn(run), place.key);
    } else {
      kanban.mark(place);
    }
  },
}));

/**
 * The button of a card's menu, for a member who may change something.
 * @param {CardDrawing & { card: Card, row?: string }} props
 */
export function MoreButton({ card, row = '', writable, setMenu, ...drawing }) {
  const mine = menuOf(card, row, drawing);
  return !writable ? null : h('button', {
    type: 'button',
    class: 'card__more',
    'aria-label': tr('Actions for {label}', { label: card.ticket.label }),
    'aria-haspopup': 'menu',
    'aria-expanded': String(mine !== null),
    onClick: (/** @type {MouseEvent} */ event) => {
      if (event.currentTarget instanceof HTMLElement) {
        setMenu(mine === null ? { id: card.id, row, kind: 'actions', button: event.currentTarget } : null);
      }
    },
  }, h(Icon, { name: 'more' }));
}

/**
 * The open menu of a card.
 * @param {CardDrawing & { card: Card, row?: string }} props
 */
export function OpenCardMenu({ card, row = '', actions, setMenu, ...drawing }) {
  const mine = menuOf(card, row, drawing);
  return mine === null ? null : h(CardMenu, { card, kind: mine.kind, button: mine.button, actions, close: () => setMenu(null) });
}

/**
 * How many cards there are; with a filter, how many of them it left.
 * @param {readonly Card[]} cards
 * @param {number} total
 * @returns {string}
 */
export const counted = (cards, total) => (cards.length === total ? String(total) : tr('{here} of {count}', { here: cards.length, count: total }));

/** The button that shows more of the cards, when some are left. @param {{ shown: number, of: number, more: () => void }} props */
export const ShowMore = ({ shown, of, more }) => (of <= shown
  ? null
  : h('button', { type: 'button', class: 'more col__more', onClick: more }, tr('Show {more} more of {count}', { more: Math.min(PAGE, of - shown), count: of })));
