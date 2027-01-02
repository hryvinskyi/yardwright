// @ts-check
/** Which pipelines a machine has, and the beginning of a new one. */

import { isFocusLost } from './focus-lost.js';
import { Field } from './kanban-form-parts.js';
import { isName } from './machine-pipelines-form.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./machine-pipelines.js').Listed} Listed */
/** @typedef {import('./machine-pipelines-desk.js').PipelinesDesk} PipelinesDesk */

/** Why a new pipeline cannot have a name; `null` when it can. @param {string} name @param {readonly Listed[]} pipelines */
const whyNot = (name, pipelines) => {
  if (!isName(name)) {
    return tr('A name has 1 to 40 lowercase letters, digits and hyphens, and begins with a letter or a digit.');
  }
  return pipelines.some((one) => one.name === name) ? tr('A pipeline has that name already.') : null;
};

const opened = (/** @type {Promise<void>} */ done) => {
  done.catch((error) => console.error('yw: a pipeline could not be opened', error));
};

/** What a new one is called and begins with. @param {{ id: string, listener: string, pipelines: readonly Listed[], desk: PipelinesDesk }} props */
function NewPipeline({ id, listener, pipelines, desk }) {
  const [name, setName] = useState('');
  const [from, setFrom] = useState('');
  const [why, setWhy] = useState(/** @type {string | null} */ (null));
  const field = useRef(/** @type {HTMLInputElement | null} */ (null));
  return h(
    'form',
    {
      class: 'setup__group',
      'aria-label': tr('New pipeline'),
      noValidate: true,
      onSubmit: (/** @type {SubmitEvent} */ event) => {
        event.preventDefault();
        const wrong = whyNot(name.trim(), pipelines);
        setWhy(wrong);
        if (wrong === null) {
          opened(desk.choose(listener, name.trim(), from === '' ? null : from));
        } else {
          field.current?.focus();
        }
      },
    },
    h('h4', {}, tr('New pipeline')),
    h(
      'div',
      { class: 'setup__pair' },
      h(Field, {
        id: `${id}-name`,
        label: tr('Name'),
        children: [
          h('input', {
            key: 'field',
            ref: field,
            id: `${id}-name`,
            class: 'input mono',
            autocomplete: 'off',
            autocapitalize: 'none',
            spellcheck: false,
            value: name,
            'aria-invalid': why === null ? undefined : 'true',
            'aria-describedby': why === null ? undefined : `${id}-name-why`,
            onInput: (/** @type {Event} */ { currentTarget }) => {
              if (currentTarget instanceof HTMLInputElement) {
                setName(currentTarget.value);
                setWhy(null);
              }
            },
          }),
          why === null ? null : h('p', { key: 'why', class: 'field-error', id: `${id}-name-why`, role: 'alert' }, why),
        ],
      }),
      h(Field, {
        id: `${id}-from`,
        label: tr('Begin with'),
        children: h('select', {
          class: 'input',
          id: `${id}-from`,
          onInput: (/** @type {Event} */ { currentTarget }) => {
            if (currentTarget instanceof HTMLSelectElement) {
              setFrom(currentTarget.value);
            }
          },
        }, h('option', { value: '', selected: from === '' }, tr('No steps')), pipelines.filter(({ unfit }) => unfit === null).map((one) => h('option', { key: one.name, value: one.name, selected: one.name === from }, tr('A copy of {name}', { name: one.name })))),
      }),
    ),
    h('div', { class: 'acts' }, h('button', { type: 'submit', class: 'btn' }, tr('Begin'))),
  );
}

/** @param {{ id: string, listener: string, card: Extract<import('./machine-pipelines-desk.js').Card, { kind: 'listed' }>, desk: PipelinesDesk }} props */
export function PipelineList({ id, listener, card: { pipelines, saved }, desk }) {
  const element = useRef(/** @type {HTMLElement | null} */ (null));
  useLayoutEffect(() => {
    if (isFocusLost()) {
      element.current?.focus();
    }
  }, []);
  return h(
    'section',
    { class: 'setup', 'aria-label': tr('Pipelines there'), tabIndex: -1, ref: element },
    h('p', { class: 'hint' }, tr('The orders of steps that a run there can follow. Each is a file in .git/yw/pipelines of that checkout, besides those that come with yw.')),
    h('p', { class: 'setup__saved', role: 'status' }, saved === null ? null : tr('Saved {name}. The runs that begin next can follow it.', { name: saved })),
    h('ul', { class: 'pipes' }, pipelines.map(({ name, title, unfit, hasFile, canChange }) => h(
      'li',
      { key: name },
      h(
        'div',
        {},
        h('p', { class: 'pipes__name' }, h('b', { class: 'mono' }, name), hasFile ? null : h('span', { class: 'tag' }, tr('Comes with yw'))),
        title === null ? null : h('p', {}, title),
        unfit === null ? null : h('p', { class: 'field-error' }, tr('No run can follow it: {why}', { why: unfit })),
      ),
      h('button', { type: 'button', class: 'btn btn--small', 'aria-label': canChange ? tr('Open {name}', { name }) : tr('Look at {name}', { name }), onClick: () => opened(desk.choose(listener, name)) }, canChange ? tr('Open') : tr('Look')),
    ))),
    h(NewPipeline, { id: `${id}-new`, listener, pipelines, desk }),
    h('div', { class: 'acts' }, h('button', { type: 'button', class: 'btn', onClick: () => desk.close(listener) }, tr('Close'))),
  );
}
