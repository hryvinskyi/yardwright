// @ts-check
/**
 * Picking the changes that are to be checked together: out of the pull requests and the branches that the machine
 * tells of, or by the name of a branch. What was picked stands above them in the order in which it is joined.
 */

import { addTyped, canPick, pick, pickPull, takeOut } from './candidate-choice.js';
import { withSignsShown } from './hidden-signs.js';
import { Field } from './kanban-form-parts.js';
import { PullFacts, PullTitle } from './kanban-pull-facts.js';
import { FieldError, SearchField, Standing, Theirs, typedInto } from './kanban-start-parts.js';
import { listNote } from './kanban-starts.js';
import { h, useLayoutEffect, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./candidate-choice.js').Choice} Choice */
/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-starts.js').StartsKnown} StartsKnown */
/** @typedef {Pick<ReturnType<typeof import('./kanban-starts-desk.js').createStartsDesk>, 'known' | 'look' | 'again'>} Starts */

/** @typedef {{ choice: Choice, change: (choice: Choice) => void }} Choosing */

/** How many branches stand in the list at once. */
const MOST_BRANCHES = 50;

/** Whether the branch of a change may have to be typed: the machine did not name every one, or the person typed one already. @param {StartsKnown} known @param {Choice} choice */
export const takesNames = ({ told, list }, { hasTyped }) => hasTyped || (told === null ? list.standing === 'failed' : !told.allBranches);

/** Takes a change out. The focus goes to the one that stands in its place then, or to the first field. @param {Choosing & { branch: string }} props */
const TakeOut = ({ choice, change, branch }) => h('button', {
  type: 'button',
  class: 'x',
  'aria-label': tr('Take {label} out', { label: withSignsShown(branch) }),
  onClick: (/** @type {Event} */ { currentTarget }) => {
    if (currentTarget instanceof HTMLElement) {
      const row = currentTarget.closest('li');
      const near = (row?.nextElementSibling ?? row?.previousElementSibling)?.querySelector('button') ?? currentTarget.closest('fieldset')?.querySelector('input');
      near?.focus();
    }
    change(takeOut(choice, branch));
  },
}, '×');

/** @param {Choosing} props */
const Picked = ({ choice, change }) => (choice.picked.length === 0 ? null : h(
  'div',
  { class: 'candidate-check__picked' },
  h('ol', { 'aria-label': tr('Picked changes') }, choice.picked.map((branch, at) => h(
    'li',
    { key: branch },
    h('span', {}, `${at + 1}. `, h(Theirs, { text: branch })),
    h(TakeOut, { choice, change, branch }),
  ))),
  choice.picked.length < 2 ? null : h('p', { class: 'hint' }, tr('They are joined in this order.')),
));

/** One change that can be picked. @param {{ on: boolean, out?: boolean, turn: (on: boolean) => void, children: import('./preact.js').ComponentChildren }} props */
const Pickable = ({ on, out = false, turn, children }) => h(
  'label',
  { class: 'choice' },
  h('input', {
    type: 'checkbox',
    checked: on,
    disabled: out,
    onInput: (/** @type {Event} */ { currentTarget }) => {
      if (currentTarget instanceof HTMLInputElement) {
        turn(currentTarget.checked);
      }
    },
  }),
  h('span', {}, children),
);

/** What the field for the name of a branch is called. @param {StartsKnown['told']} told */
export function whyTyped(told) {
  if (told === null) {
    return tr('The branches are not read, so type the name.');
  }
  return told.allBranches ? tr('The name of a branch') : tr('Not every branch is here. Type the name of another one.');
}

/** A branch by its name. @param {Choosing & { told: StartsKnown['told'], why: string | null }} props */
function TypedBranch({ choice, change, told, why }) {
  const add = () => change(addTyped(choice));
  return h(Field, {
    id: 'check-branch',
    label: whyTyped(told),
    children: [
      h(
        'div',
        { class: 'candidate-check__typed' },
        h('input', {
          class: 'input mono',
          id: 'check-branch',
          autocomplete: 'off',
          autocapitalize: 'off',
          spellcheck: false,
          maxLength: 255,
          value: choice.typed,
          'aria-invalid': why === null ? undefined : 'true',
          'aria-describedby': why === null ? undefined : 'check-branch-error',
          onInput: typedInto((typed) => change({ ...choice, typed, hasTyped: true })),
          onKeyDown: (/** @type {KeyboardEvent} */ event) => {
            // `Enter` in a field of a form sends the form; here it adds the branch.
            if (event.key === 'Enter') {
              event.preventDefault();
              add();
            }
          },
        }),
        h('button', { type: 'button', class: 'btn', onClick: add }, tr('Add')),
      ),
      h(FieldError, { id: 'check-branch-error', why }),
    ],
  });
}

/** The branches that the machine names, folded while there are pull requests to choose from. @param {Choosing & { known: StartsKnown, why: string | null }} props */
function Branches({ choice, change, known, why }) {
  const [sought, setSought] = useState('');
  const [turned, setTurned] = useState(/** @type {boolean | null} */ (null));
  const { told, list } = known;
  const branches = told?.branches ?? [];
  const fitting = branches.filter((name) => name.toLowerCase().includes(sought.trim().toLowerCase()));
  const shown = fitting.slice(0, MOST_BRANCHES);
  const isOpen = why !== null || (turned ?? (list.standing === 'failed' || choice.hasTyped));
  return h(
    'details',
    {
      class: 'more-facts',
      open: isOpen,
      onToggle: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLDetailsElement && currentTarget.open !== isOpen) {
          setTurned(currentTarget.open);
        }
      },
    },
    h('summary', {}, tr('Branches')),
    h(
      'div',
      { class: 'more-facts__fields' },
      branches.length === 0 ? null : h(
        'div',
        { class: 'choices' },
        h(SearchField, { label: tr('Search the branches'), value: sought, take: setSought }),
        h('div', { class: 'hint', role: 'status' }, shown.length === 0
          ? tr('No branch fits.')
          : shown.length < fitting.length ? tr('Only the {length} that came first are here. Search for the others.', { length: shown.length }) : null),
        shown.length === 0 ? null : h('div', { class: 'choices choices--long' }, shown.map((name) => h(Pickable, {
          key: name,
          on: choice.picked.includes(name),
          turn: (on) => change(on ? pick(choice, name) : takeOut(choice, name)),
          children: h(Theirs, { text: name }),
        }))),
      ),
      takesNames(known, choice) ? h(TypedBranch, { choice, change, told, why }) : null,
    ),
  );
}

/**
 * @param {Choosing & { on: Machine, known: StartsKnown, starts: Starts, hasTitle: boolean, why: string | null }} props `on` is the
 *   checkout that is asked, `hasTitle` whether a title of its own stands over it, and `why` what is wrong with a name that was typed
 */
export function PickedByHand({ choice, change, on, known, starts, hasTitle, why }) {
  const [search, setSearch] = useState('');
  const { list, told } = known;
  useLayoutEffect(() => starts.look(on, search.trim()), [on.listener, search.trim()]);
  return h(
    'fieldset',
    { class: 'choices', 'aria-label': hasTitle ? undefined : tr('These ones') },
    hasTitle ? h('legend', {}, tr('Which changes')) : null,
    h(Picked, { choice, change }),
    h(SearchField, { label: tr('Search the pull requests'), value: search, take: setSearch }),
    h(Standing, { look: list, asking: tr('Looking at the pull requests on {host}…', { host: on.host }), note: listNote(list), again: () => starts.again('list') }),
    list.pulls.length === 0 ? null : h('div', { class: 'choices choices--long' }, list.pulls.map((pull) => h(Pickable, {
      key: pull.pr,
      on: canPick(pull) && choice.picked.includes(pull.branch),
      out: !canPick(pull),
      turn: (isOn) => change(isOn ? pickPull(choice, pull) : takeOut(choice, pull.branch)),
      children: [h(PullTitle, { pull }), h(PullFacts, { pull, whyNot: canPick(pull) ? null : tr('Its branch is not in the repository of the project, so it cannot be picked.') })],
    }))),
    told === null && !takesNames(known, choice) ? null : h(Branches, { choice, change, known, why }),
  );
}
