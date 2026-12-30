// @ts-check
/**
 * The board: its filters, a column for each step of the work and the shelves of what waits and what
 * was completed, or the same cards as a list, what can be done with the marked ones, the window of an
 * item and the form asked for. It draws the state it is given; what a person does goes to the store.
 */

import { plural } from './amount-text.js';
import { AlertSwitch } from './kanban-alerts-view.js';
import { counted } from './kanban-card-parts.js';
import { ColumnView, Shelf } from './kanban-columns-view.js';
import { DeleteWork } from './kanban-delete-work-view.js';
import { RequestDialog, hasDialog } from './kanban-dialog.js';
import { NO_FILTER, filtered, narrows } from './kanban-filter.js';
import { Filters, ViewSwitch } from './kanban-filters-view.js';
import { giveFocus } from './kanban-focus.js';
import { shownColumns } from './kanban-hidden-columns.js';
import { hiddenHere, withoutHidden } from './kanban-hidden-parts.js';
import { FOLDED_AT_FIRST, grouped, isTheQueues, ordered } from './kanban-list.js';
import { ListView } from './kanban-list-view.js';
import { needsViewer } from './kanban-next-steps.js';
import { deskOn, useBoardOnPage } from './kanban-on-page.js';
import { Hidden } from './kanban-parts.js';
import { useKeptFocus, useMenuOfButton } from './kanban-redrawn.js';
import { RefusedMove, Standing } from './kanban-standing.js';
import { markedCards } from './kanban-together.js';
import { TogetherBar } from './kanban-together-bar.js';
import { TogetherForm } from './kanban-together-form.js';
import { ItemWindow } from './kanban-window.js';
import { h, useEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-cards.js').ColumnId} ColumnId */
/** @typedef {import('./kanban-columns-view.js').Drag} Drag */
/** @typedef {import('./kanban-card-parts.js').OpenMenu} OpenMenu */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */
/** @typedef {import('./kanban-store.js').KanbanState} KanbanState */

/** @param {{ kanban: Kanban, writable: boolean }} props */
const NoItems = ({ kanban, writable }) => h(
  'div',
  { class: 'notice-page' },
  h('h2', {}, 'This project has no open items'),
  h('p', {}, 'Write down the first thing to do. When its areas are known, you or your agents can claim it.'),
  writable ? h('button', { type: 'button', class: 'btn btn--pri', onClick: () => kanban.ask('new', null) }, 'Create an item') : null,
  h('p', { class: 'faint' }, 'In a terminal: ', h('span', { class: 'mono' }, 'yw new "Export orders as CSV"')),
);

/** Which completed items are shown. @param {import('./kanban-cards.js').Board} board */
const historyNote = ({ historyDays, historyCut }) => {
  const cut = historyCut ? ', the oldest left out: there are too many to show' : '';
  return `Completed in the last ${historyDays} days${cut}. Older work whose check waits for a person is here too.`;
};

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
  useKeptFocus(opened?.id ?? null, markedCards(state)[0]?.id ?? null, focusCard);

  const actions = useBoardOnPage({ root, kanban, writable, page, menu, setMenu });

  if (board === null) {
    return [
      h('div', { class: 'bar-top' }, h('h1', { tabIndex: -1 }, 'Kanban')),
      state.failed || state.stream === 'ended'
        ? h(Standing, { kanban, state })
        : h('p', { class: 'note', role: 'status' }, 'Reading the board…'),
    ];
  }

  const { hidden, hiddenParts, filter, layout } = state;
  const narrowed = narrows(filter);
  const passed = filtered(board.cards, filter);
  const seen = withoutHidden(passed, filter, hiddenParts);
  const clear = () => {
    kanban.narrow(NO_FILTER);
    root.querySelector('input')?.focus();
  };
  /** @type {import('./kanban-card-parts.js').CardDrawing} */
  const drawing = { kanban, writable, control: state.control, opened: opened?.id ?? null, marked: state.marks.ids, menu, setMenu, actions, runDetails: !hiddenParts.has('runs'), now };
  const asList = layout.view === 'list';
  const shown = shownColumns({ board, filter, hidden });
  const onPhone = shown.find(({ id }) => id === phone) ?? shown[0];
  const columns = asList ? [] : shown.map((column) => {
    const isIn = (/** @type {import('./kanban-cards.js').Card} */ card) => card.column === column.id;
    const cards = ordered(seen.filter(isIn), layout);
    return {
      column,
      cards,
      total: board.cards.filter(isIn).length,
      narrowed,
      left: passed.filter(isIn).length - cards.length,
      onPhone: column === onPhone,
      drag,
      setDrag,
      asQueued: isTheQueues(layout.sort),
      ...drawing,
    };
  });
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
        h(Filters, { kanban, state, cards: board.cards, labels: board.choices.labels, seen: seen.length, clear, page }),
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
        groups: grouped(seen, layout, board.me),
        totals: new Map(grouped(board.cards, layout, board.me).map(({ key, cards }) => [key, cards.length])),
        notes: { 'column-history': historyNote(board) },
        folded,
        setFolded,
        none: passed.length > 0 ? hiddenHere(passed.length) : 'No card matches the filters.',
        clear: narrowed ? clear : null,
        byColumn: layout.group === 'column',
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
        starts: state.starts,
        ask: asked.ask,
        id: asked.id,
        pick: asked.pick,
        now,
      })
      : null,
    h(DeleteWork, { key: `delete ${state.deletion.of?.run ?? ''}`, desk: kanban.deletion, known: state.deletion }),
    together === null ? null : h(TogetherForm, { key: `together ${together.act}`, kanban, state, board, together }),
    opened === null && state.said !== '' ? h('div', { class: 'toast-region', role: 'status' }, state.said) : null,
    h(Hidden, { children: plural(seen.length, 'card') }),
  ];
}
