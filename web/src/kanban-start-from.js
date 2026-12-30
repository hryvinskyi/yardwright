// @ts-check
/**
 * Where the form of a start has the run begin: at the base branch, at an open pull request, or at the work
 * of another run, as the chosen machine tells of them; and what can be said of the pull request the run opens.
 */

import { ChoiceRows } from './kanban-choice-rows.js';
import { nameIn } from './kanban-find-item.js';
import { Field } from './kanban-form-parts.js';
import { openedWith, settledPoint } from './kanban-start-like.js';
import { FieldError, Standing, Theirs, typedInto } from './kanban-start-parts.js';
import { NOT_ASKED, goesOnIn, moreOf, namesPull, onAnother, pointEntries, pointRows, pointStops, runNote, tooOld } from './kanban-start-point.js';
import { AboutPull, WhichPull } from './kanban-start-pull.js';
import { h, useLayoutEffect, useState } from './preact.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-start-point.js').StartsKnown} StartsKnown */
/** @typedef {import('./kanban-start-parts.js').PlaceProps} PlaceProps */

/** What the form holds of the pull request that the run opens. @typedef {{ base: string, branch: string, opens: string }} More */

/** Why the server did not take a field, by the field's name. @typedef {import('./kanban-dialog.js').BodyProps['refused']} Refused */

/**
 * Where the run begins, as the person says it. It outlives the choice of a machine, and what was asked of the
 * machines is given up when the form goes.
 * @param {Pick<import('./kanban-dialog.js').BodyProps, 'kanban' | 'pick' | 'item'>} props
 */
export function useBeginning({ kanban, pick, item }) {
  const [opened] = useState(() => openedWith(pick, item));
  const [point, setPoint] = useState(opened.point);
  const [search, setSearch] = useState('');
  const [more, setMore] = useState(/** @type {More} */ ({ base: opened.base, branch: '', opens: '' }));
  const [isOpen, setOpen] = useState(opened.base !== '');
  useLayoutEffect(() => () => kanban.starts.leave(), []);
  return {
    /** The run that this one is to be like; none for any other. */
    run: opened.run,
    point,
    setPoint,
    search,
    setSearch,
    more,
    setMore,
    isOpen,
    setOpen,

    /** @param {StartsKnown} starts */
    goesOnIn: (starts) => goesOnIn(point, starts),

    /** The person chooses a machine, in place of another or of none. @param {Machine | null} to @param {Machine | null} before */
    turnTo(to, before) {
      if (to?.listener !== before?.listener) {
        setPoint(onAnother(point));
      }
    },
  };
}

/** The runs whose work another can begin from. @param {PlaceProps & { cards: readonly import('./kanban-cards.js').Card[] }} props */
function WhichRun({ kanban, known: { told, list }, on, point, setPoint, cards }) {
  const runs = told?.runs ?? [];
  const chosen = runs.find(({ run }) => run === point.run);
  return h(
    'fieldset',
    { class: 'choices' },
    h('legend', {}, 'Which run'),
    told === null
      ? h(Standing, { look: list, asking: `Looking at the runs on ${on.host}…`, note: null, again: () => kanban.starts.again('list') })
      : h('div', { class: 'hint', role: 'status' }, runs.length === 0 ? `${on.host} has no run that another can begin from.` : told.allRuns ? null : 'Not every run is here.'),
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
      h('span', {}, h('b', {}, h(Theirs, { text: branch })), h('small', {}, `${nameIn(cards, String(item))} · ${run}`), pull === null ? null : h('small', {}, `Pull request ${pull}`)),
    ))),
    chosen === undefined ? null : h('p', { class: 'hint' }, runNote(chosen)),
  );
}

/**
 * What can be said of the pull request that the run opens, folded: most runs leave it to their machine.
 * @param {{
 *   hasBase: boolean,
 *   known: StartsKnown,
 *   on: Machine,
 *   more: More,
 *   setMore: (more: More) => void,
 *   isOpen: boolean,
 *   setOpen: (isOpen: boolean) => void,
 *   whyNot: (field: string) => string | null,
 * }} props
 */
function MoreOfPull({ hasBase, known: { told }, on, more, setMore, isOpen, setOpen, whyNot }) {
  /** @param {{ name: 'base' | 'branch', label: string, hint: string, list?: string, disabled?: boolean }} field */
  const named = ({ name, label, hint, list, disabled = false }) => {
    const id = `kb-${name}`;
    const why = whyNot(name);
    return h(Field, {
      id,
      label,
      hint,
      children: [
        h('input', {
          class: 'input mono',
          id,
          name,
          list,
          disabled,
          maxLength: 255,
          autocomplete: 'off',
          autocapitalize: 'off',
          spellcheck: false,
          value: more[name],
          'aria-invalid': why === null ? undefined : 'true',
          'aria-describedby': `${id}-error ${id}-hint`,
          onInput: typedInto((value) => setMore({ ...more, [name]: value })),
        }),
        h(FieldError, { id: `${id}-error`, why }),
      ],
    });
  };
  const isOld = !on.beginsFrom;
  const branches = told?.branches ?? [];
  return h(
    'details',
    {
      class: 'more-facts',
      open: isOpen,
      onToggle: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLDetailsElement) {
          setOpen(currentTarget.open);
        }
      },
    },
    h('summary', {}, 'More about its pull request'),
    h(
      'div',
      { class: 'more-facts__fields' },
      !hasBase ? null : [
        named({
          name: 'base',
          label: 'Base branch',
          hint: 'They work from it, and a pull request of theirs goes to it. Leave it empty for the one the run settings on that machine name.',
          list: branches.length === 0 ? undefined : 'kb-bases',
        }),
        h('datalist', { id: 'kb-bases' }, branches.map((branch) => h('option', { key: branch, value: branch }))),
      ],
      named({
        name: 'branch',
        label: 'Branch name',
        hint: isOld ? tooOld(on) : 'The branch the run makes for its work. Leave it empty and the machine names it.',
        disabled: isOld,
      }),
      h(Field, {
        id: 'kb-opens',
        label: 'It opens',
        children: [
          h(
            'select',
            {
              class: 'input',
              id: 'kb-opens',
              name: 'opens',
              disabled: isOld,
              'aria-describedby': 'kb-opens-error',
              onInput: (/** @type {Event} */ { currentTarget }) => {
                if (currentTarget instanceof HTMLSelectElement) {
                  setMore({ ...more, opens: currentTarget.value });
                }
              },
            },
            [['', 'As the machine is set'], ['draft', 'Draft'], ['ready', 'Ready for review']]
              .map(([value, words]) => h('option', { key: value, value, selected: value === more.opens }, words)),
          ),
          h(FieldError, { id: 'kb-opens-error', why: whyNot('opens') }),
        ],
      }),
    ),
  );
}

/** The fields of a request that are drawn under the choice of the place. */
const OF_PLACE = ['from', 'head'];

/**
 * The fields of where a run begins on the machine chosen, why the form cannot be sent with them, what of a run
 * like another is gone, and the fields beside which they say why the server refused them.
 * @param {ReturnType<typeof useBeginning>} beginning
 * @param {{ on: Machine | null, refused: Refused, cards: readonly import('./kanban-cards.js').Card[] }
 *   & Pick<import('./kanban-dialog.js').BodyProps, 'kanban' | 'starts'>} props
 * @returns {{ fields: Children, stops: string | null, gone: readonly string[], says: readonly string[] }}
 */
export function useStartFrom(beginning, { kanban, on, starts, refused, cards }) {
  const { point: held, setPoint, search, setSearch, more, setMore, isOpen, setOpen } = beginning;
  const known = on !== null && starts.listener === on.listener ? starts : NOT_ASKED;
  const { point, gone } = settledPoint(held, known, on);
  const typed = held.kind === 'pull' && namesPull(held.typed) ? held.typed.trim() : '';
  const asks = on !== null && on.beginsFrom && (held.kind !== 'base' || isOpen);
  useLayoutEffect(() => {
    if (on !== null && asks) {
      kanban.starts.look(on, search.trim());
      kanban.starts.find(on, typed);
    } else if (starts.listener !== null && starts.listener !== on?.listener) {
      kanban.starts.leave();
    }
  }, [on?.listener, asks, search.trim(), typed]);

  const said = moreOf(point, known);
  const says = on === null ? [] : [...OF_PLACE, ...(said === null ? [] : ['branch', 'opens']), ...(said?.hasBase === true ? ['base'] : [])];
  const isOfMore = refused !== null && says.includes(refused.field) && !OF_PLACE.includes(refused.field);
  useLayoutEffect(() => {
    if (isOfMore) {
      setOpen(true);
    }
  }, [isOfMore]);

  if (on === null) {
    return { fields: null, stops: null, gone: [], says };
  }
  const place = { kanban, known, on, point, setPoint };
  const fields = [
    h(ChoiceRows, {
      key: 'point',
      legend: 'Start from',
      name: 'point',
      hint: on.beginsFrom ? null : tooOld(on),
      rows: pointRows(on).map(({ kind, title, out }) => ({
        value: kind, title, says: [], out, on: point.kind === kind, choose: () => setPoint({ ...point, kind, isCopied: false }),
      })),
    }),
    h(FieldError, { key: 'refused', id: 'kb-point-error', why: refused !== null && OF_PLACE.includes(refused.field) ? refused.why : null }),
    point.kind === 'pull' ? [h(WhichPull, { key: 'pull', search, setSearch, ...place }), h(AboutPull, { key: 'about', ...place })] : null,
    point.kind === 'run' ? h(WhichRun, { key: 'run', cards, ...place }) : null,
    said === null ? null : h(MoreOfPull, {
      key: 'more', hasBase: said.hasBase, known, on, more, setMore, isOpen, setOpen, whyNot: (field) => (refused?.field === field ? refused.why : null),
    }),
    pointEntries(point, known).map(([name, value]) => h('input', { key: name, type: 'hidden', name, value })),
  ];
  return { fields, stops: pointStops(point, known, on), gone: gone === null ? [] : [gone], says };
}
