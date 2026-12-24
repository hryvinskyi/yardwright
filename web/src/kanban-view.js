// @ts-check
/**
 * The board: its filters, a column for each step of the work, the shelves of what waits and what
 * was completed, the window of an item and the form asked for. It draws the state it is given; what
 * a person does goes to the store.
 */

import { ColumnView, Shelf, counted } from './kanban-columns-view.js';
import { RequestDialog, hasDialog } from './kanban-dialog.js';
import { NO_FILTER, addressOf, filtered, narrows, spotAt } from './kanban-filter.js';
import { Filters } from './kanban-filters-view.js';
import { giveFocus } from './kanban-focus.js';
import { boardKeys } from './kanban-keys.js';
import { COLUMNS, needsViewer } from './kanban-moves.js';
import { Anchor, Hidden, plural } from './kanban-parts.js';
import { ItemWindow } from './kanban-window.js';
import { h, useEffect, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-cards.js').ColumnId} ColumnId */
/** @typedef {import('./kanban-columns-view.js').Drag} Drag */
/** @typedef {import('./kanban-columns-view.js').Drawing} Drawing */
/** @typedef {import('./kanban-columns-view.js').OpenMenu} OpenMenu */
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
      ? h('button', { type: 'button', class: 'banner__action', onClick: () => kanban.ask(next.request, refused.id) }, next.label)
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
 * Closes a menu whose button left the page: its card was drawn again elsewhere or is gone. The focus
 * the menu had goes to the card.
 * @param {OpenMenu | null} menu
 * @param {(menu: null) => void} setMenu
 * @param {(id: number) => void} focusCard
 * @returns {void}
 */
function useMenuOfButton(menu, setMenu, focusCard) {
  const left = useRef(/** @type {number | null} */ (null));
  useLayoutEffect(() => {
    if (menu !== null && !menu.button.isConnected) {
      left.current = menu.id;
      setMenu(null);
    } else if (left.current !== null) {
      const id = left.current;
      left.current = null;
      if (document.activeElement === document.body) {
        focusCard(id);
      }
    }
  });
}

/**
 * What the board needs of the page it stands in.
 * @typedef {object} PagePorts
 * @property {(text: string) => Promise<void>} copy
 * @property {(link: import('./kanban-references.js').Link) => void} follow opens an address
 * @property {string} origin the address of this service, before a path
 * @property {() => Date} now
 */

/**
 * @param {{ kanban: Kanban, state: KanbanState, root: HTMLElement, page: PagePorts, now: Date }} props
 */
export function KanbanView({ kanban, state, root, page, now }) {
  const { board, opened, asked, focus } = state;
  const [menu, setMenu] = useState(/** @type {OpenMenu | null} */ (null));
  const [drag, setDrag] = useState(/** @type {Drag | null} */ (null));
  const [phone, setPhone] = useState(/** @type {ColumnId} */ ('ready'));
  const heading = useRef(/** @type {HTMLHeadingElement | null} */ (null));
  const writable = board?.writable === true && state.stream !== 'ended';

  useEffect(() => {
    if (focus.turn > 0) {
      giveFocus(root, focus.card, heading.current);
    }
  }, [focus.turn]);

  useLayoutEffect(() => {
    const onKeyDown = boardKeys({ root, kanban, writable, openMenu: setMenu });
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [writable]);

  useMenuOfButton(menu, setMenu, (id) => giveFocus(root, id, heading.current));

  if (board === null) {
    return [
      h('div', { class: 'bar-top' }, h('h1', { tabIndex: -1 }, 'Kanban')),
      state.failed || state.stream === 'ended'
        ? h(Standing, { kanban, state })
        : h('p', { class: 'note', role: 'status' }, 'Reading the board…'),
    ];
  }

  /** @type {import('./kanban-menu.js').MenuActions} */
  const actions = {
    ask: (ask, id) => {
      setMenu(null);
      kanban.ask(ask, id);
    },
    move: (id, to) => {
      setMenu(null);
      kanban.move(id, to);
    },
    follow: (link) => {
      setMenu(null);
      const spot = spotAt(link.href);
      if (spot === null) {
        page.follow(link);
      } else {
        kanban.open(spot.item, spot.session);
      }
    },
    showMoves: () => setMenu(menu === null ? null : { ...menu, kind: 'moves' }),
    copyLink: (item, session = null) => {
      setMenu(null);
      const link = `${page.origin}${addressOf({ filter: NO_FILTER, spot: { item, session } })}`;
      page.copy(link).then(() => kanban.say('Link copied.'), () => kanban.say(link));
    },
  };
  const narrowed = narrows(state.filter);
  const seen = filtered(board.cards, state.filter);
  /** @type {Drawing} */
  const drawing = { kanban, writable, control: state.control, opened: opened?.id ?? null, menu, setMenu, actions, drag, setDrag, now };
  const columns = COLUMNS.map((column) => ({
    column,
    cards: seen.filter((card) => card.column === column.id),
    total: board.cards.filter((card) => card.column === column.id).length,
    narrowed,
    onPhone: column.id === phone,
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
        waiting === 0
          ? null
          : h('button', { type: 'button', class: 'needs-count', onClick: () => kanban.narrow({ who: 'needs' }) }, 'Needs you ', h('b', {}, String(waiting))),
        state.stream === 'reconnecting' ? h('span', { class: 'conn', role: 'status' }, 'Reconnecting…') : null,
        writable
          ? h('button', { type: 'button', class: 'btn btn--pri board-new', onClick: () => kanban.ask('new', null) }, 'New item')
          : null,
        h(Filters, { kanban, state, cards: board.cards, seen: seen.length }),
      ),
      opened === null ? notices : null,
      h(
        'label',
        { class: 'phone-switch' },
        h(Hidden, { children: 'Column' }),
        h(
          'select',
          {
            class: 'input',
            onChange: (/** @type {Event} */ event) => {
              const { currentTarget } = event;
              const to = COLUMNS.find((column) => currentTarget instanceof HTMLSelectElement && column.id === currentTarget.value);
              setPhone(to?.id ?? phone);
            },
          },
          columns.map(({ column, cards, total }) => h('option', { key: column.id, value: column.id, selected: column.id === phone }, `${column.name} · ${counted(cards, total)}`)),
        ),
      ),
    ),
    board.cards.length === 0
      ? h(NoItems, { kanban, writable })
      : [
        h('div', { class: 'cols' }, columns.filter(({ column }) => !column.shelf).map((props) => h(ColumnView, { key: props.column.id, ...props }))),
        h('div', { class: 'shelves' }, columns.filter(({ column }) => column.shelf).map((props) => h(Shelf, { key: props.column.id, note: props.column.id === 'history' ? historyNote(board) : '', ...props }))),
      ],
    opened === null
      ? null
      : h(ItemWindow, { key: 'window', kanban, state, opened, actions, menu, setMenu, clock: page.now, now, refusal: h(RefusedMove, { kanban, state }), notice: h(Standing, { kanban, state, inWindow: true }) }),
    asked !== null && hasDialog(asked.ask)
      ? h(RequestDialog, {
        key: `${asked.ask} ${asked.id ?? ''}`,
        kanban,
        board,
        control: state.control,
        looked: state.looked,
        brief: state.brief,
        ask: asked.ask,
        id: asked.id,
        pick: asked.pick,
      })
      : null,
    opened === null && state.said !== '' ? h('div', { class: 'toast-region', role: 'status' }, state.said) : null,
    h(Hidden, { children: plural(seen.length, 'card') }),
  ];
}
