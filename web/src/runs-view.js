// @ts-check
/**
 * The managed runs as a list: one row a run, which leads its member to what it did and anybody else to its
 * item, with what its member can do with it behind a button. It draws the state it is given; only the open menu is its own.
 */

import { SHOWS, narrows } from './agents-place.js';
import { ageText } from './age-text.js';
import { clockText } from './clock-text.js';
import { DeleteWork } from './kanban-delete-work-view.js';
import { likeAddress } from './kanban-first-form.js';
import { FormDialog } from './kanban-form-dialog.js';
import { Lock, Refusal, entriesOf } from './kanban-form-sending.js';
import { filledWith } from './kanban-filled.js';
import { Hidden, Icon, Reference, StateLabel, When, Who } from './kanban-parts.js';
import { pathOf } from './kanban-paths.js';
import { useMenuOfButton } from './kanban-redrawn.js';
import { isAtWork, runFacts, runLabel } from './kanban-runs.js';
import { Menu } from './menu.js';
import { Nobody } from './nobody-works.js';
import { h, useState } from './preact.js';
import { MOST, titleOf } from './run-list.js';
import { RunNameField } from './run-name-field.js';
import { SHOW_WORDS } from './runs-filters.js';
import { useKeptRow } from './runs-focus.js';

/** @typedef {import('./run-list.js').ListedRun} ListedRun */
/** @typedef {import('./runs-store.js').Runs} Runs */
/** @typedef {import('./runs-store.js').RunsState} RunsState */
/** The open menu of a run, and the button it hangs from. @typedef {{ run: string, button: HTMLElement }} OpenMenu */

/**
 * What its member can do with a run. Only one that is over goes into the archive, has its work deleted, or
 * another one started like it: that form is over the board, which says when the item is not free.
 * @param {ListedRun} listed
 * @param {Runs} runs
 * @param {(path: string) => void} follow
 * @returns {readonly import('./menu.js').Entry[]}
 */
function entriesFor(listed, runs, follow) {
  const { run, item, marks, standing } = listed;
  if (marks === null) {
    return [];
  }
  const { pinned, archived } = marks;
  return [
    { label: 'Rename…', run: () => runs.askName(listed) },
    { label: pinned ? 'Unpin' : 'Pin to the top', run: () => runs.mark(listed, { pinned: !pinned }) },
    ...(archived || !isAtWork(standing)
      ? [{ label: archived ? 'Bring back' : 'Move to the archive', run: () => runs.mark(listed, { archived: !archived }) }]
      : []),
    ...(isAtWork(standing) || item === null ? [] : [{ label: 'Start another like it…', run: () => follow(likeAddress(item.id, run)) }]),
    // The list does not say where a run began, nor on which machine it worked.
    ...(isAtWork(standing) ? [] : [{ label: 'Delete its work…', run: () => runs.deletion.open({ run, name: titleOf(listed), host: null, branch: 'unknown' }) }]),
  ];
}

/**
 * @param {{
 *   listed: ListedRun,
 *   rests: boolean,
 *   everyone: boolean,
 *   writable: boolean,
 *   open: ((menu: OpenMenu) => void),
 *   isOpen: boolean,
 *   now: Date,
 * }} props `rests` says whether the run's machine carries it no more, and `everyone` whether the list
 *   shows the runs of others too
 */
function Row({ listed, rests, everyone, writable, open, isOpen, now }) {
  const { run, item, name, standing, holder, mine, moreItems, started, changed, marks } = listed;
  const title = titleOf(listed);
  const isNew = marks?.isNew === true;
  const about = `run-${run}`;
  const facts = [
    ...(moreItems === 0 ? [] : [`and ${moreItems} more item${moreItems === 1 ? '' : 's'}`]),
    ...runFacts(standing),
  ];
  return h(
    'li',
    { class: 'row', 'data-run': run },
    h('span', { class: isNew ? 's s--review' : undefined, 'aria-hidden': 'true' }),
    h(
      'div',
      {},
      item === null
        ? h('span', { class: 'row__t' }, title)
        : h('a', { class: 'row__t', href: pathOf({ item: item.id, part: mine ? { run, helper: null } : null }), 'aria-describedby': about }, title),
      h(
        'div',
        { class: 'row__m' },
        isNew ? h('b', { class: 'row__new' }, 'New') : null,
        marks?.pinned === true ? h('span', { class: 'tag' }, 'Pinned') : null,
        item === null ? h('span', {}, 'Its item is gone') : h(Reference, { named: item.ticket, open: null }),
        name === null || item === null ? null : h('span', { class: 'row__of' }, item.title),
        facts.length === 0 ? null : h('span', {}, facts.join(' · ')),
      ),
    ),
    h(
      'div',
      { class: 'row__e' },
      h('div', { class: 'row__s', id: about }, everyone ? h(Who, { person: holder }) : null, h(StateLabel, { label: runLabel(standing, rests ? 'resting' : 'unknown') })),
      h('span', { class: 'age', title: `Changed ${clockText(changed, now)}, started ${clockText(started, now)}` }, h(Hidden, { children: 'Changed ' }), ageText(changed, now)),
      writable && marks !== null
        ? h('button', {
          type: 'button',
          class: 'card__more',
          'aria-label': `Actions for ${title}`,
          'aria-haspopup': 'menu',
          'aria-expanded': String(isOpen),
          onClick: (/** @type {MouseEvent} */ { currentTarget }) => {
            if (currentTarget instanceof HTMLElement) {
              open({ run, button: currentTarget });
            }
          },
        }, h(Icon, { name: 'more' }))
        : null,
    ),
  );
}

/** Asks for the name of a run. @param {{ runs: Runs, naming: NonNullable<RunsState['naming']> }} props */
function Naming({ runs, naming: { title, name, sending, why } }) {
  const close = () => runs.askName(null);
  return h(FormDialog, {
    title: `Rename “${title}”`,
    send: 'Save',
    busy: sending,
    stops: null,
    close,
    putAway: { words: 'Cancel', run: close },
    submit: ({ currentTarget }) => {
      if (currentTarget instanceof HTMLFormElement) {
        runs.rename(filledWith(entriesOf(currentTarget)).text('name'));
      }
    },
    children: [h(Lock, { key: 'fields', busy: sending, children: h(RunNameField, { name }) }), h(Refusal, { key: 'why', why })],
  });
}

/** Why no run is shown, and the way to those there are. @param {{ runs: Runs, place: import('./agents-place.js').Place }} props */
function Empty({ runs, place }) {
  if (!narrows(place)) {
    const archive = (/** @type {string} */ words) => h('button', { type: 'button', class: 'mini', onClick: () => runs.narrow({ show: 'archived' }) }, words);
    return place.whose === 'all'
      ? h(Nobody, {
        title: 'Nobody has a run here',
        children: h('p', { class: 'faint' }, 'Yours may be ', archive('in the archive'), '.'),
      })
      : h(Nobody, {
        title: 'You have no runs here',
        children: h(
          'p',
          { class: 'faint' },
          'There may be more: ',
          h('button', { type: 'button', class: 'mini', onClick: () => runs.narrow({ whose: 'all' }) }, 'everyone’s runs'),
          ' and ',
          archive('those in the archive'),
          '.',
        ),
      });
  }
  const { show, q } = place;
  const by = [
    ...(show === SHOWS[0] ? [] : [`is under “${SHOW_WORDS[show]}”`]),
    ...(q.trim() === '' ? [] : [`has “${q.trim()}” in its name, title or number`]),
  ];
  return h(
    'p',
    { class: 'note', role: 'status' },
    `No run${place.whose === 'all' ? '' : ' of yours'} ${by.join(' and ')}.`,
  );
}

/** What the list says when it does not follow the runs. @param {{ runs: Runs, state: RunsState, now: Date }} props */
function StandsStill({ runs, state: { stream, failed, readAt }, now }) {
  if (stream === 'live' && !failed) {
    return null;
  }
  return h(
    'p',
    { class: 'note', role: 'status' },
    'The list stands still. ',
    readAt === null ? null : ['This is how it was at ', h(When, { at: readAt, now }), '. '],
    stream === 'reconnecting' ? 'Reconnecting…' : null,
    stream === 'live' ? h('button', { type: 'button', class: 'mini', onClick: () => runs.refresh() }, 'Read it again') : null,
  );
}

/**
 * @param {{ runs: Runs, state: RunsState, follow: (path: string) => void, now: Date }} props `follow` goes to another page
 */
export function RunsView({ runs, state, follow, now }) {
  const [menu, setMenu] = useState(/** @type {OpenMenu | null} */ (null));
  const { place, limit, list, current, failed, stream, control, naming, deletion, said } = state;
  useKeptRow();
  useMenuOfButton(menu, setMenu);
  const toast = said === '' ? null : h('div', { key: 'said', class: 'toast-region', role: 'status' }, said);
  if (list === null || (failed && !current)) {
    return [
      failed || stream === 'ended'
        ? h('p', { key: 'none', class: 'note', role: 'alert' }, 'The runs could not be read. ', stream === 'ended' ? null : h('button', { type: 'button', class: 'mini', onClick: () => runs.refresh() }, 'Read them again'))
        : h('p', { key: 'none', class: 'note', role: 'status' }, 'Reading the runs…'),
      toast,
    ];
  }
  const { runs: rows, more, writable } = list;
  const resting = new Set(control.machines.flatMap((machine) => machine.resting));
  const meant = menu === null ? undefined : rows.find(({ run }) => run === menu.run);
  const close = () => setMenu(null);
  return [
    h(StandsStill, { key: 'still', runs, state, now }),
    rows.length === 0 && current
      ? h(Empty, { key: 'none', runs, place })
      : h(
        'ul',
        { key: 'rows', class: 'runs', 'aria-label': 'Runs', 'aria-busy': current ? undefined : 'true' },
        rows.map((listed) => h(Row, {
          key: listed.run,
          listed,
          rests: listed.mine && resting.has(listed.run),
          everyone: place.whose === 'all',
          writable,
          open: setMenu,
          isOpen: menu?.run === listed.run,
          now,
        })),
      ),
    h('p', { key: 'count', class: 'visually-hidden', role: 'status' }, current && rows.length > 0 ? `${more ? 'The first ' : ''}${rows.length} run${rows.length === 1 ? '' : 's'}` : ''),
    !more || !current
      ? null
      : limit < MOST
        ? h('button', { key: 'more', type: 'button', class: 'more', onClick: () => runs.more() }, 'Show more')
        : h('p', { key: 'more', class: 'note' }, `The first ${MOST} are shown. Look for the others by their name or number.`),
    menu === null || meant === undefined
      ? null
      : h(Menu, {
        key: 'menu',
        label: `Actions for ${titleOf(meant)}`,
        entries: entriesFor(meant, runs, follow).map((entry) => ({
          ...entry,
          run: () => {
            close();
            menu.button.focus();
            entry.run();
          },
        })),
        button: menu.button,
        close,
      }),
    naming === null ? null : h(Naming, { key: 'naming', runs, naming }),
    h(DeleteWork, { key: `delete ${deletion.of?.run ?? ''}`, desk: runs.deletion, known: deletion }),
    toast,
  ];
}
