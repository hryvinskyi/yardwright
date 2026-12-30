// @ts-check
/** The part of the settings that says in which editor the files of a run are opened. */

import { LONGEST_PATTERN, patternFault } from './editor-pattern.js';
import { EDITORS } from './editors.js';
import { Field } from './kanban-form-parts.js';
import { h, useState } from './preact.js';
import { NotKept, oneOf } from './settings-choices.js';
import { Part } from './settings-part.js';
import { tr, trCount, trOf } from './translate.js';

/** @typedef {import('./editors.js').EditorId} EditorId */
/** @typedef {import('./editors.js').OwnEditor} OwnEditor */
/** @typedef {Pick<import('./editors.js').EditorChoice, 'chosen' | 'choose' | 'own' | 'keepOwn'>} Editors */

/** @type {readonly { value: EditorId, label: string, says?: string }[]} */
const CHOICES = Object.freeze([
  { value: 'none', label: tr('None') },
  .../** @type {(keyof typeof EDITORS)[]} */ (Object.keys(EDITORS)).map((value) => ({ value, label: EDITORS[value].name })),
  { value: 'own', label: tr('Another one'), says: tr('You say by which address it opens a file.') },
]);

/** @type {Readonly<Record<import('./editor-pattern.js').PatternFault, string>>} */
const FAULTS = Object.freeze({
  signs: tr('An address has no spaces and only the letters, digits and signs of a plain keyboard.'),
  long: trCount('The address is longer than one character.', 'The address is longer than {count} characters.', LONGEST_PATTERN),
  scheme: tr('Begin with the scheme of the editor, like myeditor://.'),
  browser: tr('Your browser opens such an address itself. Begin with the scheme of the editor, like myeditor://.'),
  path: tr('Write {path} once, where the file goes.', { path: '{path}' }),
});

/** What is wrong with what was typed. @param {OwnEditor} typed @returns {{ field: keyof OwnEditor, why: string } | null} */
function wrongWith({ name, pattern }) {
  if (name === '') {
    return { field: 'name', why: tr('Name the editor. Its button on an item is called so.') };
  }
  const fault = patternFault(pattern);
  return fault === null ? null : { field: 'pattern', why: FAULTS[fault] };
}

/** @param {{ own: OwnEditor | null, keep: (own: OwnEditor) => boolean }} props */
function OwnForm({ own, keep }) {
  const [wrong, setWrong] = useState(/** @type {ReturnType<typeof wrongWith>} */ (null));
  const [said, setSaid] = useState(/** @type {'saved' | 'unkept' | null} */ (null));
  const onSubmit = (/** @type {SubmitEvent} */ event) => {
    event.preventDefault();
    if (!(event.currentTarget instanceof HTMLFormElement)) {
      return;
    }
    const { elements } = event.currentTarget;
    /** @param {keyof OwnEditor} field */
    const text = (field) => {
      const input = elements.namedItem(field);
      return input instanceof HTMLInputElement ? input.value.trim() : '';
    };
    const typed = { name: text('name'), pattern: text('pattern') };
    const found = wrongWith(typed);
    setWrong(found);
    if (found === null) {
      setSaid(keep(typed) ? 'saved' : 'unkept');
      return;
    }
    setSaid(null);
    const refused = elements.namedItem(found.field);
    if (refused instanceof HTMLInputElement) {
      refused.focus();
    }
  };
  /** @param {{ field: keyof OwnEditor, label: string, hint: string, isMono?: boolean }} props */
  const typing = ({ field, label, hint, isMono = false }) => {
    const id = `own-editor-${field}`;
    const isWrong = wrong?.field === field;
    return h(Field, {
      id,
      label,
      hint,
      children: [
        h('input', {
          key: 'input',
          class: isMono ? 'input mono' : 'input',
          id,
          name: field,
          autocomplete: 'off',
          autocapitalize: 'none',
          spellcheck: false,
          defaultValue: own?.[field] ?? '',
          'aria-invalid': isWrong,
          'aria-describedby': isWrong ? `${id}-why ${id}-hint` : `${id}-hint`,
        }),
        isWrong ? h('p', { key: 'why', class: 'field-error', id: `${id}-why`, role: 'alert' }, wrong.why) : null,
      ],
    });
  };
  return h(
    'form',
    { class: 'settings__form settings__one', 'aria-label': tr('Another editor'), noValidate: true, onSubmit },
    typing({ field: 'name', label: trOf('an editor', 'Name'), hint: tr('As you call it.') }),
    typing({
      field: 'pattern',
      label: tr('Address'),
      hint: tr('The address from the documentation of the editor, with {path} where the file goes and {line} where its line goes, like myeditor://open?file={path}&line={line}. yw only opens it as a link: it cannot run a command.', { path: '{path}', line: '{line}' }),
      isMono: true,
    }),
    h('div', { class: 'acts' }, h('button', { type: 'submit', class: 'btn' }, tr('Save'))),
    said === 'unkept' ? h(NotKept, {}) : null,
    h('p', { class: 'hint', role: 'status' }, said === 'saved' ? tr('Saved. The files of a run open in it.') : ''),
  );
}

/** @param {{ editors: Editors }} props */
export function Editor({ editors }) {
  const [unkept, setUnkept] = useState(false);
  // One that was not described yet is chosen once it is.
  const [isDescribing, setDescribing] = useState(false);
  const own = editors.own();
  const value = isDescribing ? 'own' : editors.chosen();
  /** @param {EditorId} picked */
  const pick = (picked) => {
    const isUndescribed = picked === 'own' && own === null;
    setDescribing(isUndescribed);
    setUnkept(!isUndescribed && !editors.choose(picked));
  };
  return h(
    Part,
    {
      id: 'settings-editor',
      title: tr('Editor'),
      says: tr('Kept in this browser, for all its tabs. The files of a run are opened on this computer, unless you say at your machine, further down, that it is another one.'),
    },
    oneOf({ legend: tr('What opens the files of a run'), name: 'editor', value, options: CHOICES, pick }),
    unkept ? h(NotKept, {}) : null,
    value === 'own' ? h(OwnForm, {
      own,
      keep: (typed) => {
        const isKept = editors.keepOwn(typed);
        setDescribing(!isKept);
        return isKept;
      },
    }) : null,
  );
}
