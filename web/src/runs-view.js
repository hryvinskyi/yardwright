// @ts-check
/**
 * The managed runs as a list: one row a run, which leads its member to what it did and anybody else to its
 * item, with what its member can do with it behind a button. It draws the state it is given; only the open menu is its own.
 */

import { ALL_RUNS, SHOWS, narrows } from './agents-place.js';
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
import { SHOW_WORDS, hostOf } from './runs-filters.js';
import { useKeptRow } from './runs-focus.js';
import { tr, trCount, trList, trWith } from './translate.js';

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
    { label: tr('Rename…'), run: () => runs.askName(listed) },
    { label: pinned ? tr('Unpin') : tr('Pin to the top'), run: () => runs.mark(listed, { pinned: !pinned }) },
    ...(archived || !isAtWork(standing)
      ? [{ label: archived ? tr('Bring back') : tr('Move to the archive'), run: () => runs.mark(listed, { archived: !archived }) }]
      : []),
    ...(isAtWork(standing) || item === null ? [] : [{ label: tr('Start another like it…'), run: () => follow(likeAddress(item.id, run)) }]),
    // The list does not say where a run began, nor on which machine it worked.
    ...(isAtWork(standing) ? [] : [{ label: tr('Delete its work…'), run: () => runs.deletion.open({ run, name: titleOf(listed), host: null, branch: 'unknown' }) }]),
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
    ...(moreItems === 0 ? [] : [trCount('and 1 more item', 'and {count} more items', moreItems)]),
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
        isNew ? h('b', { class: 'row__new' }, tr('New')) : null,
        marks?.pinned === true ? h('span', { class: 'tag' }, tr('Pinned')) : null,
        item === null ? h('span', {}, tr('Its item is gone')) : h(Reference, { named: item.ticket, open: null }),
        name === null || item === null ? null : h('span', { class: 'row__of' }, item.title),
        facts.length === 0 ? null : h('span', {}, facts.join(' · ')),
      ),
    ),
    h(
      'div',
      { class: 'row__e' },
      h('div', { class: 'row__s', id: about }, everyone ? h(Who, { person: holder }) : null, h(StateLabel, { label: runLabel(standing, rests ? 'resting' : 'unknown') })),
      h('span', { class: 'age', title: tr('Changed {changed}, started {started}', { changed: clockText(changed, now), started: clockText(started, now) }) }, h(Hidden, { children: `${tr('Changed')} ` }), ageText(changed, now)),
      writable && marks !== null
        ? h('button', {
          type: 'button',
          class: 'card__more',
          'aria-label': tr('Actions for {title}', { title }),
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
    title: tr('Rename “{title}”', { title }),
    send: tr('Save'),
    busy: sending,
    stops: null,
    close,
    putAway: { words: tr('Cancel'), run: close },
    submit: ({ currentTarget }) => {
      if (currentTarget instanceof HTMLFormElement) {
        runs.rename(filledWith(entriesOf(currentTarget)).text('name'));
      }
    },
    children: [h(Lock, { key: 'fields', busy: sending, children: h(RunNameField, { name }) }), h(Refusal, { key: 'why', why })],
  });
}

/** Why no run is shown, and the way to those there are. @param {{ runs: Runs, state: RunsState }} props */
function Empty({ runs, state }) {
  const { place, list } = state;
  const archive = (/** @type {string} */ words) => h('button', { type: 'button', class: 'mini', onClick: () => runs.narrow({ show: 'archived' }) }, words);
  if (!narrows(place)) {
    return place.whose === 'all'
      ? h(Nobody, {
        title: tr('Nobody has a run here'),
        children: h('p', { class: 'faint' }, trWith('Yours may be {place}.', { place: archive(tr('in the archive')) })),
      })
      : h(Nobody, {
        title: tr('You have no runs here'),
        children: h(
          'p',
          { class: 'faint' },
          trWith('There may be more: {everyone} and {archived}.', {
            everyone: h('button', { type: 'button', class: 'mini', onClick: () => runs.narrow({ whose: 'all' }) }, tr('everyone’s runs')),
            archived: archive(tr('those in the archive')),
          }),
        ),
      });
  }
  const { machine, show, q } = place;
  const isOnOne = machine !== ALL_RUNS.machine;
  const there = list?.machine ?? null;
  if (there !== null && !narrows({ ...place, machine: ALL_RUNS.machine })) {
    /** @type {Readonly<Record<'host' | 'place', string | ReturnType<typeof archive>>>} */
    const said = { host: there.host, place: archive(tr('in the archive')) };
    return h('p', { class: 'note', role: 'status' }, trWith('Your runs on {host} are all {place}.', said));
  }
  const by = [
    ...(isOnOne ? [tr('worked on {host}', { host: hostOf(state) ?? tr('that machine') })] : []),
    ...(show === SHOWS[0] ? [] : [tr('is under “{show}”', { show: SHOW_WORDS[show] })]),
    ...(q.trim() === '' ? [] : [tr('has “{words}” in its name, title or number', { words: q.trim() })]),
  ];
  return h(
    'p',
    { class: 'note', role: 'status' },
    place.whose === 'all' && !isOnOne ? tr('No run {does}.', { does: trList(by) }) : tr('No run of yours {does}.', { does: trList(by) }),
  );
}

/**
 * @param {{ runs: Runs, state: RunsState, follow: (path: string) => void, now: Date }} props `follow` goes to another page
 */
export function RunsView({ runs, state, follow, now }) {
  const [menu, setMenu] = useState(/** @type {OpenMenu | null} */ (null));
  const { place, limit, list, current, failed, isOver, control, naming, deletion, said } = state;
  useKeptRow();
  useMenuOfButton(menu, setMenu);
  const toast = said === '' ? null : h('div', { key: 'said', class: 'toast-region', role: 'status' }, said);
  if (list === null || (failed && !current)) {
    return [
      failed || isOver
        ? h('p', { key: 'none', class: 'note', role: 'alert' }, tr('The runs could not be read.'), ' ', isOver ? null : h('button', { type: 'button', class: 'mini', onClick: () => runs.refresh() }, tr('Read them again')))
        : h('p', { key: 'none', class: 'note', role: 'status' }, tr('Reading the runs…')),
      toast,
    ];
  }
  const { runs: rows, more, writable } = list;
  const resting = new Set(control.machines.flatMap((machine) => machine.resting));
  const meant = menu === null ? undefined : rows.find(({ run }) => run === menu.run);
  const close = () => setMenu(null);
  return [
    rows.length === 0 && current
      ? h(Empty, { key: 'none', runs, state })
      : h(
        'ul',
        { key: 'rows', class: 'runs', 'aria-label': tr('Runs'), 'aria-busy': current ? undefined : 'true' },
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
    h('p', { key: 'count', class: 'visually-hidden', role: 'status' }, current && rows.length > 0 ? (more ? trCount('The first run', 'The first {count} runs', rows.length) : trCount('1 run', '{count} runs', rows.length)) : ''),
    !more || !current
      ? null
      : limit < MOST
        ? h('button', { key: 'more', type: 'button', class: 'more', onClick: () => runs.more() }, tr('Show more'))
        : h('p', { key: 'more', class: 'note' }, tr('The first {most} are shown. Look for the others by their name or number.', { most: MOST })),
    menu === null || meant === undefined
      ? null
      : h(Menu, {
        key: 'menu',
        label: tr('Actions for {title}', { title: titleOf(meant) }),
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
