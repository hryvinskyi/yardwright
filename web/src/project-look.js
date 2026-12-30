// @ts-check
/** The part of the project's page with its name and its colour, which an admin changes for everybody. */

import { Field } from './kanban-form-parts.js';
import { Lock, Refusal } from './kanban-form-sending.js';
import { COLOURS } from './kanban-labels.js';
import { Label } from './kanban-label-view.js';
import { begun, colouredAs, followed, isMeanwhile, isUntouched, lookOf, namedAs } from './look-draft.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { Part } from './settings-part.js';
import { useMaking } from './use-making.js';

/** @typedef {import('./project-gateway.js').Project} Project */

/** The most characters of a name. */
const LONGEST = 60;

const PART = Object.freeze({ id: 'project-look', title: 'Name and colour', says: 'How everybody sees this project: in the left panel and in the title of each page.' });

/** The project as it is shown: its name, or its slug where it has none. @param {{ project: Pick<Project, 'slug' | 'look'> }} props */
export const Shown = ({ project: { slug, look: { name, colour } } }) => h(Label, { label: { name: name ?? slug, colour } });

/** What the commands call the project. @param {{ slug: string }} props */
const Slug = ({ slug }) => h('p', { class: 'hint' }, 'Commands, addresses and ', h('span', { class: 'mono' }, '.yw.toml'), ' call it ', h('span', { class: 'mono' }, slug), ', and that never changes.');

/**
 * @param {{ desk: import('./project-desk.js').ProjectDesk, project: Project }} props
 */
function LookForm({ desk, project }) {
  const { look, slug } = project;
  const [draft, setDraft] = useState(() => begun(look));
  const [isSaved, setSaved] = useState(false);
  const field = useRef(/** @type {HTMLInputElement | null} */ (null));
  const { busy, why, make } = useMaking(() => setSaved(true));
  const form = followed(draft, look);
  const isMoved = isMeanwhile(form, look);
  const isIdle = isUntouched(form) && !isMoved;
  useLayoutEffect(() => {
    if (form !== draft) {
      setDraft(form);
    }
  });

  /** @param {import('./look-draft.js').LookDraft} next */
  const edit = (next) => {
    setSaved(false);
    setDraft(next);
  };
  /** @param {SubmitEvent} event */
  const onSubmit = (event) => {
    event.preventDefault();
    if (busy || isIdle) {
      return;
    }
    setSaved(false);
    make(async () => {
      const answer = await desk.saveLook(lookOf(form), isMoved ? look : form.seen);
      return answer.kind === 'made' ? '' : answer.why;
    }).catch((error) => console.error('yw: the look of the project could not be saved', error));
  };

  return h(
    'form',
    { class: 'settings__form', onSubmit, 'aria-label': PART.title },
    h(
      Lock,
      {
        busy,
        children: [
          h(Field, {
            id: 'project-name',
            label: 'Name',
            hint: `${LONGEST} characters at most. Without a name it is shown as ${slug}.`,
            children: h('input', {
              class: 'input',
              id: 'project-name',
              ref: field,
              maxLength: LONGEST,
              autocomplete: 'off',
              value: form.typed,
              'aria-describedby': 'project-name-hint',
              onInput: (/** @type {Event} */ { currentTarget }) => {
                if (currentTarget instanceof HTMLInputElement) {
                  edit(namedAs(form, currentTarget.value));
                }
              },
            }),
          }),
          h(
            'fieldset',
            { class: 'choices colours' },
            h('legend', {}, 'Colour'),
            COLOURS.map((colour) => h(
              'label',
              { class: 'check', key: colour },
              h('input', { type: 'radio', name: 'colour', value: colour, checked: colour === form.colour, onInput: () => edit(colouredAs(form, colour)) }),
              h(Label, { label: { name: colour, colour } }),
            )),
          ),
        ],
      },
    ),
    h('div', { class: 'project-meanwhile', role: 'status' }, isMoved
      ? h('p', {}, 'Somebody changed it after you began. Now it is ', h(Shown, { project }), '. Nothing of yours is saved yet.')
      : null),
    h(Refusal, { why }),
    h(
      'div',
      { class: 'acts' },
      h('button', { type: 'submit', class: 'btn btn--pri', key: 'save', disabled: busy, 'aria-disabled': isIdle ? 'true' : undefined }, isMoved ? 'Save mine' : 'Save'),
      isMoved ? h('button', {
        type: 'button',
        class: 'btn',
        key: 'take',
        disabled: busy,
        onClick: () => {
          edit(begun(look));
          field.current?.focus();
        },
      }, 'Take theirs') : null,
      h('span', { class: 'faint', key: 'saved', role: 'status' }, isSaved && isIdle ? 'Saved.' : null),
    ),
  );
}

/** @param {{ desk: import('./project-desk.js').ProjectDesk, project: Project, mayChange: boolean }} props */
export const NameAndColour = ({ desk, project, mayChange }) => h(
  Part,
  PART,
  mayChange ? h(LookForm, { desk, project }) : h('p', {}, h(Shown, { project })),
  h(Slug, { slug: project.slug }),
);
