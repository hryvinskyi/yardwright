// @ts-check
/**
 * The form in which a person has a run go back to an earlier place, with what the agent is to do from there:
 * where that is, whether the files go back too, and what comes of it.
 */

import { filesOfRun } from './files-place.js';
import { FIELDS, formOfBack } from './kanban-back.js';
import { LISTEN, tending } from './kanban-control.js';
import { filledWith, placeOfRunIn } from './kanban-filled.js';
import { Field, Stops } from './kanban-form-parts.js';
import { When } from './kanban-parts.js';
import { runAsk } from './kanban-run-ask.js';
import { RunWays } from './kanban-run-forms.js';
import { placeIn } from './kanban-turns.js';
import { claimOfRun } from './kanban-whose.js';
import { LONGEST } from './kanban-words.js';
import { h, useState } from './preact.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./kanban-turns.js').Place} Place */

/** The ids of what says why the files stay, and of what comes of it. */
const WHY_NOT = 'kb-back-files';
const COMES = 'kb-back-says';

/** What a place is called, with its moment, by what the place is. */
const PLACES = Object.freeze({
  turn: (/** @type {import('./preact.js').ComponentChildren} */ time) => trWith('The answer of {time}', { time }),
  return: (/** @type {import('./preact.js').ComponentChildren} */ time) => trWith('Where it was before you went back at {time}', { time }),
});

/**
 * Where the run goes back to, told so that a person knows it from the others.
 * @param {{ place: Place, where: import('./kanban-back.js').Where & { at: Date }, now: Date }} props
 */
const WhereTo = ({ place, where: { at, session, begins }, now }) => h(
  'div',
  { class: 'field' },
  h('p', {}, h('b', {}, PLACES[place.kind](h(When, { at, now }))), session === null ? null : h('span', { class: 'dim' }, ` · ${session}`)),
  begins === '' ? null : h('p', { class: 'dim' }, place.kind === 'return' ? tr('The last answer was then: “{begins}”', { begins }) : tr('“{begins}”', { begins })),
);

/**
 * The fields of the form. What was typed stays while the run moves on under it.
 * @param {import('./kanban-dialog.js').BodyProps} props
 * @returns {import('./kanban-dialog.js').Fields}
 */
export function useGoBack({ kanban, card, item, pick, control, draft, now }) {
  const [begun] = useState(() => filledWith(draft));
  const [withFiles, setWithFiles] = useState(begun.text(FIELDS.files) !== '');
  const { run: key, place: named } = placeOfRunIn(pick);
  const place = placeIn(named);
  const run = item?.runs.find((one) => one.run === key) ?? null;
  const { feed } = kanban.state();
  const { where, whyNoFiles, says, goesOn, stops } = formOfBack({
    run,
    claim: claimOfRun(card, key),
    tended: run === null ? 'unknown' : tending(control, run),
    words: feed?.words ?? null,
    steps: feed?.steps ?? [],
    place,
    withFiles,
  });
  const machine = goesOn && stops === null ? runAsk('resume', card, key, control) : null;
  const inTheWay = stops ?? machine?.stops ?? null;
  const { at } = where;
  return {
    stops: inTheWay,
    fields: [
      place === null || at === null ? null : h(WhereTo, { place, where: { ...where, at }, now }),
      h(Field, {
        id: 'kb-instead',
        label: tr('What to do instead'),
        children: h('textarea', {
          class: 'textarea',
          id: 'kb-instead',
          name: 'text',
          rows: 3,
          required: true,
          maxLength: LONGEST,
          defaultValue: begun.text('text'),
          'data-sends': true,
          ...filesOfRun(key, run?.machine?.id ?? null),
        }),
      }),
      h(
        'div',
        { class: 'field' },
        h(
          'label',
          { class: 'check' },
          h('input', {
            type: 'checkbox',
            name: FIELDS.files,
            value: 'yes',
            checked: withFiles && whyNoFiles === null,
            disabled: whyNoFiles !== null,
            'aria-describedby': whyNoFiles === null ? COMES : WHY_NOT,
            onInput: (/** @type {Event} */ { currentTarget }) => {
              if (currentTarget instanceof HTMLInputElement) {
                setWithFiles(currentTarget.checked);
              }
            },
          }),
          tr('Bring the files back too'),
        ),
        whyNoFiles === null ? null : h('p', { class: 'hint', id: WHY_NOT }, whyNoFiles),
      ),
      h('div', { class: 'field', id: COMES }, says.map((words) => h('p', { key: words, class: 'dim' }, words))),
      h('input', { type: 'hidden', name: 'run', value: key }),
      h('input', { type: 'hidden', name: FIELDS.to, value: named }),
      goesOn ? h('input', { type: 'hidden', name: FIELDS.goesOn, value: 'yes' }) : null,
      h(Stops, { why: inTheWay }),
      // To have the run go on there by hand takes these words nowhere: only asking the machine from here does.
      machine === null ? null : h(RunWays, { ways: machine.ways.filter(({ command }) => command === LISTEN) }),
    ],
  };
}
