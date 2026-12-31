// @ts-check
/**
 * Where the form of a start has the run begin: at the base branch, at an open pull request, or at the work
 * of another run, as the chosen machine tells of them.
 */

import { ChoiceRows } from './kanban-choice-rows.js';
import { tooOld } from './kanban-control.js';
import { nameIn } from './kanban-find-item.js';
import { whyNotEveryRun } from './kanban-lacks.js';
import { pullNamed } from './kanban-pull-names.js';
import { openedWith, settledPoint } from './kanban-start-like.js';
import { useMore, useMoreOfPull } from './kanban-start-more.js';
import { FieldError, Standing, Theirs } from './kanban-start-parts.js';
import { goesOnIn, moreOf, onAnother, pointRows, pointStops, runNote } from './kanban-start-point.js';
import { AboutPull, WhichPull } from './kanban-start-pull.js';
import { pointEntries } from './kanban-start-sent.js';
import { NOT_ASKED } from './kanban-starts.js';
import { h, useLayoutEffect, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-starts.js').StartsKnown} StartsKnown */
/** @typedef {import('./kanban-start-parts.js').PlaceProps} PlaceProps */

/** What the machine chosen said; what another one did is nothing of it. @param {Machine | null} on @param {StartsKnown} starts */
const saidOn = (on, starts) => (on !== null && starts.listener === on.listener ? starts : NOT_ASKED);

/**
 * Where the run begins, as the person says it. It outlives the choice of a machine, and what was asked of the
 * machines is given up when the form goes.
 * @param {Pick<import('./kanban-dialog.js').BodyProps, 'kanban' | 'pick' | 'item' | 'control'>} props
 */
export function useBeginning({ kanban, pick, item, control }) {
  const [opened] = useState(() => openedWith(pick, { item, orders: control.orders }));
  const [point, setPoint] = useState(opened.point);
  const [search, setSearch] = useState('');
  const more = useMore(opened.more);
  useLayoutEffect(() => () => kanban.starts.leave(), []);
  return {
    /** The start that this one is to be like; none for any other. */
    earlier: opened.earlier,
    note: opened.note,
    point,
    setPoint,
    search,
    setSearch,
    more,

    /** @param {StartsKnown} starts @param {Machine | null} on the machine chosen */
    goesOnIn(starts, on) {
      const known = saidOn(on, starts);
      return goesOnIn(settledPoint(point, known, on).point, known);
    },

    /** The person chooses a machine, in place of another or of none. @param {Machine | null} to @param {Machine | null} before */
    turnTo(to, before) {
      if (to?.listener !== before?.listener) {
        setPoint(onAnother(point));
      }
    },
  };
}

/** What is said over the runs that a machine named. @param {import('./kanban-starts.js').Starts} told @param {Machine} on */
const aboutRuns = (told, on) => [
  told.runs.length === 0 ? tr('{host} named no run that another can begin from.', { host: on.host }) : null,
  told.allRuns ? null : whyNotEveryRun(told, on),
].filter((words) => words !== null).join(' ');

/** The runs whose work another can begin from. @param {PlaceProps & { cards: readonly import('./kanban-cards.js').Card[] }} props */
function WhichRun({ kanban, known: { told, list }, on, point, setPoint, cards }) {
  const runs = told?.runs ?? [];
  const chosen = runs.find(({ run }) => run === point.run);
  return h(
    'fieldset',
    { class: 'choices' },
    h('legend', {}, tr('Which run')),
    told === null
      ? h(Standing, { look: list, asking: tr('Looking at the runs on {host}…', { host: on.host }), note: null, again: () => kanban.starts.again('list') })
      : h('div', { class: 'hint', role: 'status' }, aboutRuns(told, on)),
    runs.length === 0 ? null : h('div', { class: 'choices choices--long' }, runs.map(({ run, item, branch, pull }) => h(
      'label',
      { class: 'choice', key: run },
      h('input', {
        type: 'radio',
        name: 'run_choice',
        value: run,
        checked: point.run === run,
        onInput: () => setPoint({ ...point, run, isCopied: false }),
      }),
      h('span', {}, h('b', {}, h(Theirs, { text: branch })), h('small', {}, `${nameIn(cards, String(item))} · ${run}`), pull === null ? null : h('small', {}, tr('Pull request {pull}', { pull }))),
    ))),
    chosen === undefined ? null : h('p', { class: 'hint' }, runNote(chosen)),
  );
}

/** The fields of a request that are drawn under the choice of the place. */
const OF_PLACE = ['from', 'head'];

/**
 * The fields of where a run begins on the machine chosen, why the form cannot be sent with them, what of an earlier
 * start is gone, and the fields beside which they say why the server refused them.
 * @param {ReturnType<typeof useBeginning>} beginning
 * @param {{ on: Machine | null, cards: readonly import('./kanban-cards.js').Card[] }
 *   & Pick<import('./kanban-dialog.js').BodyProps, 'kanban' | 'starts' | 'refused'>} props
 * @returns {{ fields: Children, stops: string | null, gone: readonly string[], says: readonly string[] }}
 */
export function useStartFrom(beginning, { kanban, on, starts, refused, cards }) {
  const { point: held, setPoint, search, setSearch, more } = beginning;
  const known = saidOn(on, starts);
  const { point, gone } = settledPoint(held, known, on);
  const typed = held.kind === 'pull' && pullNamed(held.typed) !== null ? held.typed.trim() : '';
  const asks = on !== null && on.beginsFrom && (held.kind !== 'base' || more.isOpen);
  useLayoutEffect(() => {
    if (on !== null && asks) {
      kanban.starts.look(on, search.trim());
      kanban.starts.find(on, typed);
    } else if (starts.listener !== null && starts.listener !== on?.listener) {
      kanban.starts.leave();
    }
  }, [on?.listener, asks, search.trim(), typed]);

  const { fields: moreFields, says: moreSays } = useMoreOfPull(more, { said: moreOf(point, known), known, on, refused });

  if (on === null) {
    return { fields: null, stops: null, gone: [], says: [] };
  }
  const place = { kanban, known, on, point, setPoint };
  const fields = [
    h(ChoiceRows, {
      key: 'point',
      legend: tr('Start from'),
      name: 'point',
      hint: on.beginsFrom ? null : tooOld(on),
      rows: pointRows(on).map(({ kind, title, out }) => ({
        value: kind, title, says: [], out, on: point.kind === kind, choose: () => setPoint({ ...point, kind, isCopied: false }),
      })),
    }),
    h(FieldError, { key: 'refused', id: 'kb-point-error', why: refused !== null && OF_PLACE.includes(refused.field) ? refused.why : null }),
    point.kind === 'pull' ? [h(WhichPull, { key: 'pull', search, setSearch, ...place }), h(AboutPull, { key: 'about', ...place })] : null,
    point.kind === 'run' ? h(WhichRun, { key: 'run', cards, ...place }) : null,
    moreFields,
    pointEntries(point, known).map(([name, value]) => h('input', { key: name, type: 'hidden', name, value })),
  ];
  return { fields, stops: pointStops(point, known, on), gone: gone === null ? [] : [gone], says: [...OF_PLACE, ...moreSays] };
}
