// @ts-check
/**
 * The board: its filters, a column for each step of the work and the shelves of what waits and what
 * was completed, or the same cards as a list, what can be done with the marked ones, the window of an
 * item and the form asked for. It draws the state it is given; what a person does goes to the store.
 */

import { counted } from './kanban-card-parts.js';
import { ColumnView, Shelf } from './kanban-columns-view.js';
import { RequestDialog, hasDialog } from './kanban-dialog.js';
import { NO_FILTER, filtered, narrows } from './kanban-filter.js';
import { AlertSwitch, Filters, ViewSwitch } from './kanban-filters-view.js';
import { focusedLink, giveFocus, itemOf } from './kanban-focus.js';
import { shownColumns } from './kanban-hidden-columns.js';
import { FOLDED_AT_FIRST, grouped } from './kanban-list.js';
import { ListView } from './kanban-list-view.js';
import { needsViewer } from './kanban-next-steps.js';
import { deskOn, useBoardOnPage } from './kanban-on-page.js';
import { Anchor, Hidden, plural } from './kanban-parts.js';
import { markedCards } from './kanban-together.js';
import { TogetherBar } from './kanban-together-bar.js';
import { TogetherForm } from './kanban-together-form.js';
import { ItemWindow } from './kanban-window.js';
import { h, useEffect, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-cards.js').ColumnId} ColumnId */
/** @typedef {import('./kanban-columns-view.js').Drag} Drag */
/** @typedef {import('./kanban-card-parts.js').OpenMenu} OpenMenu */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */
/** @typedef {import('./kanban-store.js').KanbanState} KanbanState */

/** A move that was refused, with the way on. @param {{ kanban: Kanban, state: KanbanState }} props */
function RefusedMove({ kanban, state: { refused } }) {
  const { next } = refused ?? { next: null };
  return h('div', { role: 'alert' }, refused === null ? null : h(
    'div',
    { class: 'banner banner--warn refusal' },
    h('p', { class: 'banner__text' }, refused.why),
    next === null ? null : 'request' in next
      ? h('button', { type: 'button', class: 'banner__action', onClick: () => kanban.ask(next.request, refused.id, next.pick) }, next.label)
      : h(Anchor, { link: next.link, open: kanban.open, class: 'banner__action', children: next.label }),
    h('button', { type: 'button', class: 'x', 'aria-label': 'Close', onClick: kanban.settle }, '×'),
  ));
}

/**
 * What could not be read again and may be old on the screen; `null` when nothing is.
 * @param {KanbanState} state
 * @returns {string | null}
 */
function stale({ failed, opened }) {
  if (failed) {
    return 'The board could not be read.';
  }
  return opened?.status === 'failed' && opened.item !== null ? 'The item could not be read again.' : null;
}

/**
 * How the board and the open item stand with the server, when they do not simply follow it. The
 * page's frame says that the session ended; the window of an item lies over the frame, so it says it
 * again.
 * @param {{ kanban: Kanban, state: KanbanState, inWindow?: boolean }} props
 */
function Standing({ kanban, state, inWindow = false }) {
  const { stream } = state;
  if (stream === 'ended') {
    return !inWindow ? null : h('div', { class: 'banner banner--danger refusal', role: 'alert' }, h('p', { class: 'banner__text' }, 'Your session ended.'), h('a', { class: 'banner__action', href: '/ui/login' }, 'Sign in'));
  }
  const old = stale(state);
  return old === null
    ? null
    : h('div', { class: 'banner banner--warn refusal', role: 'alert' }, h('p', { class: 'banner__text' }, `${old} What you see may be old.`), h('button', { type: 'button', class: 'banner__action', onClick: () => kanban.refresh() }, 'Read it again'));
}

/** @param {{ kanban: Kanban, writable: boolean }} props */
const NoItems = ({ kanban, writable }) => h(
  'div',
  { class: 'notice-page' },
  h('h2', {}, 'This project has no open items'),
  h('p', {}, 'Write down the first thing to do. When its areas are known, you or your agents can claim it.'),
  writable ? h('button', { type: 'button', class: 'btn btn--pri', onClick: () => kanban.ask('new', null) }, 'Create an item') : null,
  h('p', { class: 'faint' }, 'In a terminal: ', h('span', { class: 'mono' }, 'yw new "Export orders as CSV"')),
);

/** How far back the completed items go. @param {import('./kanban-cards.js').Board} board */
const historyNote = ({ historyDays, historyCut }) => (historyCut
  ? `Completed in the last ${historyDays} days, the oldest left out: there are too many to show.`
  : `Completed in the last ${historyDays} days.`);

/**
 * Closes a menu whose button left the page: its card was drawn again elsewhere or is gone.
 * @param {OpenMenu | null} menu
 * @param {(menu: null) => void} setMenu
 * @returns {void}
 */
function useMenuOfButton(menu, setMenu) {
  useLayoutEffect(() => {
    if (menu !== null && !menu.button.isConnected) {
      setMenu(null);
    }
  });
}

/** No item has this number: the focus that goes to it goes to the heading of the board. */
const NO_CARD = 0;

/**
 * Keeps the focus with the card that had it, also in its menu, when the card is drawn again elsewhere
 * or is gone; in the open window, when what had it there is gone; and on the first card still marked, when
 * the bar of the marked ones had it, or their form, and what it goes back to there is gone.
 * @param {number | null} opened the item of the open window
 * @param {number} marked the first card that is marked
 * @param {(id: number) => void} focusCard
 * @returns {void}
 */
function useKeptFocus(opened, marked, focusCard) {
  const link = focusedLink();
  const ofMarked = document.activeElement?.closest('.mark-bar, [data-of-marked]') ? marked : null;
  const had = document.activeElement?.closest('.sheet') ? opened : link === null ? ofMarked : itemOf(link);
  useLayoutEffect(() => {
    if (had !== null && document.activeElement === document.body) {
      focusCard(had);
    }
  });
}

/**
 * @param {{ kanban: Kanban, state: KanbanState, root: HTMLElement, page: import('./kanban-on-page.js').PagePorts, now: Date }} props
 */
export function KanbanView({ kanban, state, root, page, now }) {
  const { board, opened, asked, together, focus } = state;
  const [menu, setMenu] = useState(/** @type {OpenMenu | null} */ (null));
  const [drag, setDrag] = useState(/** @type {Drag | null} */ (null));
  const [phone, setPhone] = useState(/** @type {ColumnId} */ ('ready'));
  const [folded, setFolded] = useState(/** @type {ReadonlySet<string>} */ (new Set(FOLDED_AT_FIRST)));
  const heading = useRef(/** @type {HTMLHeadingElement | null} */ (null));
  const row = useRef('');
  const writable = board?.writable === true && state.stream !== 'ended';
  const focusCard = (/** @type {number} */ id) => giveFocus(root, { id, row: row.current }, heading.current);

  useEffect(() => {
    if (focus.turn > 0) {
      focusCard(focus.card);
    }
  }, [focus.turn]);

  useMenuOfButton(menu, setMenu);
  useKeptFocus(opened?.id ?? null, markedCards(state)[0]?.id ?? NO_CARD, focusCard);

  const actions = useBoardOnPage({ root, kanban, writable, page, menu, setMenu });

  if (board === null) {
    return [
      h('div', { class: 'bar-top' }, h('h1', { tabIndex: -1 }, 'Kanban')),
      state.failed || state.stream === 'ended'
        ? h(Standing, { kanban, state })
        : h('p', { class: 'note', role: 'status' }, 'Reading the board…'),
    ];
  }

  const narrowed = narrows(state.filter);
  const seen = filtered(board.cards, state.filter);
  const clear = () => {
    kanban.narrow(NO_FILTER);
    root.querySelector('input')?.focus();
  };
  /** @type {import('./kanban-card-parts.js').CardDrawing} */
  const drawing = { kanban, writable, control: state.control, opened: opened?.id ?? null, marked: state.marks.ids, menu, setMenu, actions, now };
  const asList = state.layout.view === 'list';
  const { hidden, filter } = state;
  const shown = shownColumns({ board, filter, hidden });
  const onPhone = shown.find(({ id }) => id === phone) ?? shown[0];
  const columns = asList ? [] : shown.map((column) => ({
    column,
    cards: seen.filter((card) => card.column === column.id),
    total: board.cards.filter((card) => card.column === column.id).length,
    narrowed,
    onPhone: column === onPhone,
    drag,
    setDrag,
    ...drawing,
  }));
  const waiting = board.cards.filter(needsViewer).length;
  const notices = [h(Standing, { kanban, state }), h(RefusedMove, { kanban, state })];

  return [
    h(
      'div',
      {},
      h(
        'div',
        { class: 'bar-top board-top' },
        h('h1', { tabIndex: -1, ref: heading }, 'Kanban'),
        h(ViewSwitch, { kanban, state }),
        waiting === 0
          ? null
          : h('button', { type: 'button', class: 'needs-count', onClick: () => kanban.narrow({ who: 'needs' }) }, 'Needs you ', h('b', {}, String(waiting))),
        state.stream === 'reconnecting' ? h('span', { class: 'conn', role: 'status' }, 'Reconnecting…') : null,
        h(AlertSwitch, { kanban, alerts: page.alerts }),
        writable
          ? h('button', { type: 'button', class: 'btn btn--pri board-new', onClick: () => kanban.ask('new', null) }, 'New item')
          : null,
        h(Filters, { kanban, state, cards: board.cards, seen: seen.length, clear, hideColumns: page.hideColumns }),
      ),
      opened === null ? notices : null,
      asList ? null : h(
        'label',
        { class: 'phone-switch' },
        h(Hidden, { children: 'Column' }),
        h(
          'select',
          {
            class: 'input',
            onChange: (/** @type {Event} */ event) => {
              const { currentTarget } = event;
              const to = shown.find((column) => currentTarget instanceof HTMLSelectElement && column.id === currentTarget.value);
              setPhone(to?.id ?? phone);
            },
          },
          columns.map(({ column, cards, total }) => h('option', { key: column.id, value: column.id, selected: column === onPhone }, `${column.name} · ${counted(cards, total)}`)),
        ),
      ),
    ),
    board.cards.length === 0 ? h(NoItems, { kanban, writable }) : asList
      ? h(ListView, {
        groups: grouped(seen, state.layout, board.me),
        totals: new Map(grouped(board.cards, state.layout, board.me).map(({ key, cards }) => [key, cards.length])),
        notes: { 'column-history': historyNote(board) },
        folded,
        setFolded,
        clear,
        byColumn: state.layout.group === 'column',
        onRow: (to) => {
          row.current = to;
        },
        ...drawing,
      })
      : [
        h('div', { class: 'cols' }, columns.filter(({ column }) => !column.shelf).map((props) => h(ColumnView, { key: props.column.id, ...props }))),
        !shown.some(({ shelf }) => shelf) ? null : h('div', { class: 'shelves' }, columns.filter(({ column }) => column.shelf).map((props) => h(Shelf, { key: props.column.id, note: props.column.id === 'history' ? historyNote(board) : '', ...props }))),
      ],
    writable ? h(TogetherBar, { key: 'marked', kanban, state }) : null,
    opened === null
      ? null
      : h(ItemWindow, { key: 'window', kanban, state, opened, actions, desk: deskOn(page, kanban), menu, setMenu, clock: page.now, now, refusal: h(RefusedMove, { kanban, state }), notice: h(Standing, { kanban, state, inWindow: true }) }),
    asked !== null && hasDialog(asked.ask)
      ? h(RequestDialog, {
        key: `${asked.ask} ${asked.id ?? ''} ${asked.pick}`,
        kanban,
        board,
        item: opened?.item ?? null,
        control: state.control,
        looked: state.looked,
        brief: state.brief,
        ask: asked.ask,
        id: asked.id,
        pick: asked.pick,
      })
      : null,
    together === null ? null : h(TogetherForm, { key: `together ${together.act}`, kanban, state, board, together }),
    opened === null && state.said !== '' ? h('div', { class: 'toast-region', role: 'status' }, state.said) : null,
    h(Hidden, { children: plural(seen.length, 'card') }),
  ];
}
