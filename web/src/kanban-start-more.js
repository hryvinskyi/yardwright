// @ts-check
/**
 * What the form of a start says of the pull request that the run opens: where it goes, the name of its
 * branch, and whether it is a draft.
 */

import { tooOld } from './kanban-control.js';
import { Field } from './kanban-form-parts.js';
import { FieldError, typedInto } from './kanban-start-parts.js';
import { h, useLayoutEffect, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-starts.js').StartsKnown} StartsKnown */

/** What the form holds of the pull request that the run opens. @typedef {{ base: string, branch: string, opens: string }} More */

/** Why the server did not take a field, by the field's name. @typedef {import('./kanban-dialog.js').BodyProps['refused']} Refused */

/** What is said of the pull request, and whether its fields are unfolded. @typedef {ReturnType<typeof useMore>} Held */

/**
 * What the person says of the pull request. It is unfolded from the start when the form opens with some of it.
 * @param {More} opened
 */
export function useMore(opened) {
  const [more, setMore] = useState(opened);
  const [isOpen, setOpen] = useState(Object.values(opened).some((value) => value !== ''));
  return { more, setMore, isOpen, setOpen };
}

/**
 * What can be said of the pull request that the run opens, folded: most runs leave it to their machine.
 * @param {Held & { hasBase: boolean, known: StartsKnown, on: Machine, whyNot: (field: string) => string | null }} props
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
    h('summary', {}, tr('More about its pull request')),
    h(
      'div',
      { class: 'more-facts__fields' },
      !hasBase ? null : [
        named({
          name: 'base',
          label: tr('Base branch'),
          hint: tr('They work from it, and a pull request of theirs goes to it. Leave it empty for the one the run settings on that machine name.'),
          list: branches.length === 0 ? undefined : 'kb-bases',
        }),
        h('datalist', { id: 'kb-bases' }, branches.map((branch) => h('option', { key: branch, value: branch }))),
      ],
      named({
        name: 'branch',
        label: tr('Branch name'),
        hint: isOld ? tooOld(on) : tr('The branch the run makes for its work. Leave it empty and the machine names it.'),
        disabled: isOld,
      }),
      h(Field, {
        id: 'kb-opens',
        label: tr('It opens'),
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
            [['', tr('As the machine is set')], ['draft', tr('Draft')], ['ready', tr('Ready for review')]]
              .map(([value, words]) => h('option', { key: value, value, selected: value === more.opens }, words)),
          ),
          h(FieldError, { id: 'kb-opens-error', why: whyNot('opens') }),
        ],
      }),
    ),
  );
}

/**
 * The fields of the pull request that the run opens, and the names of those that say why the server refused
 * them. They unfold for a refusal of one of them.
 * @param {Held} held
 * @param {{ said: { hasBase: boolean } | null, known: StartsKnown, on: Machine | null, refused: Refused }} props `said`
 *   is what can be said of it, `null` while nothing can
 * @returns {{ fields: Children, says: readonly string[] }}
 */
export function useMoreOfPull(held, { said, known, on, refused }) {
  const says = said === null || on === null ? [] : ['branch', 'opens', ...(said.hasBase ? ['base'] : [])];
  const isRefused = refused !== null && says.includes(refused.field);
  useLayoutEffect(() => {
    if (isRefused) {
      held.setOpen(true);
    }
  }, [isRefused]);
  const fields = said === null || on === null ? null : h(MoreOfPull, {
    key: 'more', ...held, hasBase: said.hasBase, known, on, whyNot: (field) => (refused?.field === field ? refused.why : null),
  });
  return { fields, says };
}
