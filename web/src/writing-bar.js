// @ts-check
/**
 * The buttons and keys that put the marks of bold, italic, code and lists into a field of plain text, and
 * the field of a long text, which can be looked at with its marks drawn before it is saved. The field stays
 * where a person writes: a press leaves the focus and the selection in it.
 */

import { Field } from './kanban-form-parts.js';
import { Formatted, Icon } from './kanban-parts.js';
import { isComposing, keyName } from './key-name.js';
import { commandKeyOf, onMac } from './platform.js';
import { h, useLayoutEffect, useMemo, useRef, useState } from './preact.js';
import { putIn } from './put-in.js';
import { tr, trCount, trOf } from './translate.js';
import { withAddresses } from './web-addresses.js';
import { MARKS } from './writing.js';

/** @typedef {keyof typeof MARKS} Mark */

/**
 * The buttons in their order; `key` is the letter that does the same with the command key.
 * @type {readonly { mark: Mark, name: string, key: string | null }[]}
 */
const BUTTONS = Object.freeze([
  { mark: 'bold', name: tr('Bold'), key: 'b' },
  { mark: 'italic', name: tr('Italic'), key: 'i' },
  { mark: 'code', name: trOf('a mark', 'Code'), key: null },
  { mark: 'list', name: trOf('a mark', 'List'), key: null },
  { mark: 'numbered', name: tr('Numbered list'), key: null },
]);

/**
 * The marks a key puts in, if any. On a Mac they are on `⌘` alone: `⌃` moves the caret there.
 * @param {Pick<KeyboardEvent, 'key' | 'code' | 'keyCode' | 'metaKey' | 'ctrlKey' | 'shiftKey' | 'altKey' | 'isComposing'>} event
 * @param {boolean} mac
 * @returns {Mark | null}
 */
export function markOf(event, mac) {
  const isCommand = mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  if (!isCommand || event.shiftKey || event.altKey || isComposing(event)) {
    return null;
  }
  const letter = keyName(event).toLowerCase();
  return BUTTONS.find(({ key }) => key === letter)?.mark ?? null;
}

/** What a button says when it is pointed at. @param {string} name @param {string | null} key */
function titleOf(name, key) {
  const command = commandKeyOf(window);
  return key === null ? name : `${name} (${command}${command === '⌘' ? '' : '+'}${key.toUpperCase()})`;
}

/**
 * The buttons for the marks of a field, whose keys work in the field for as long as they are shown.
 * @param {{ field: import('./preact.js').RefObject<HTMLTextAreaElement | null>, disabled?: boolean }} props
 */
export function WritingBar({ field, disabled = false }) {
  const [over, setOver] = useState(0);

  /** @param {Mark} mark */
  const press = (mark) => {
    const { current: area } = field;
    if (area === null) {
      return;
    }
    area.focus();
    const { value, selectionStart, selectionEnd, maxLength } = area;
    const written = MARKS[mark]({ value, start: selectionStart, end: selectionEnd, maxLength });
    if (written.kind === 'over') {
      setOver(written.by);
      return;
    }
    putIn(area, written.from, written.to, written.words);
    area.setSelectionRange(written.start, written.end);
  };

  // The field can be another one after any drawing: a form that waits for an answer takes it away.
  useLayoutEffect(() => {
    const { current: area } = field;
    if (area === null) {
      return undefined;
    }
    /** @param {KeyboardEvent} event */
    const onKeyDown = (event) => {
      const mark = markOf(event, onMac(window));
      if (mark === null) {
        return;
      }
      event.preventDefault();
      if (!event.repeat) {
        press(mark);
      }
    };
    const onInput = () => setOver(0);
    area.toggleAttribute('data-formats', true);
    area.addEventListener('keydown', onKeyDown);
    area.addEventListener('input', onInput);
    return () => {
      area.toggleAttribute('data-formats', false);
      area.removeEventListener('keydown', onKeyDown);
      area.removeEventListener('input', onInput);
    };
  });

  return h(
    'div',
    { class: 'writing' },
    h(
      'div',
      {
        class: 'writing__marks',
        role: 'toolbar',
        'aria-label': tr('Formatting'),
        // The focus stays in the field, and so does what is selected there.
        onMouseDown: (/** @type {MouseEvent} */ event) => event.preventDefault(),
      },
      BUTTONS.map(({ mark, name, key }) => h('button', {
        key: mark,
        type: 'button',
        class: 'btn btn--icon',
        'aria-label': name,
        title: titleOf(name, key),
        disabled,
        onClick: () => press(mark),
      }, h(Icon, { name: mark }))),
    ),
    h('p', { class: 'hint', role: 'status' }, over === 0 ? null : trCount('No room for that here: 1 character too many.', 'No room for that here: {count} characters too many.', over)),
  );
}

/**
 * A text that is not saved yet, as it is shown once it is. Its web addresses are links here too; a reference
 * such as `#12` becomes one once it is saved, because only the server knows what it names.
 * @param {{ text: string }} props
 */
function Preview({ text }) {
  const words = text.trim();
  const pieces = useMemo(() => withAddresses(words), [words]);
  return h(
    'div',
    { class: 'draft__shown', role: 'group', 'aria-label': tr('Preview'), tabIndex: 0 },
    words === ''
      ? h('p', { class: 'dim' }, tr('Nothing to show yet.'))
      : h(Formatted, { text: pieces, open: null, class: 'prose' }),
  );
}

/**
 * The labelled field of a long text, with the buttons for its marks. While the person looks at the text as
 * it is going to be shown, the field keeps its place, its words, its selection and its steps back, and goes
 * with its form.
 * @param {{ id: string, name: string, label: string, rows: number, value: string, maxLength: number, hint?: string, files: import('./files-place.js').FilesAttributes }} props
 *   a `value` longer than `maxLength` stands there whole; `files` say whose files are offered in it
 */
export function LongText({ id, name, label, rows, value, maxLength, hint, files }) {
  const field = useRef(/** @type {HTMLTextAreaElement | null} */ (null));
  const [shown, setShown] = useState(/** @type {string | null} */ (null));
  const isShown = shown !== null;
  const wasShown = useRef(false);
  useLayoutEffect(() => {
    if (wasShown.current && !isShown) {
      field.current?.focus();
    }
    wasShown.current = isShown;
  }, [isShown]);

  return h(Field, {
    id,
    label,
    hint,
    children: [
      h(
        'div',
        { class: 'draft__bar' },
        h(WritingBar, { field, disabled: isShown }),
        h(
          'div',
          { class: 'seg', role: 'group', 'aria-label': tr('What to show') },
          h('button', { type: 'button', 'aria-pressed': String(!isShown), onClick: () => setShown(null) }, tr('Write')),
          h('button', { type: 'button', 'aria-pressed': String(isShown), onClick: () => setShown(field.current?.value ?? '') }, tr('Preview')),
        ),
      ),
      h(
        'div',
        { class: `draft${isShown ? ' is-shown' : ''}` },
        h('textarea', {
          ref: field,
          class: 'textarea',
          id,
          name,
          rows,
          maxLength,
          'aria-describedby': hint === undefined ? undefined : `${id}-hint`,
          defaultValue: value,
          ...files,
          // A step back is taken in the field also while it is out of sight.
          onInput: () => setShown((before) => (before === null ? null : field.current?.value ?? '')),
        }),
        shown === null ? null : h(Preview, { text: shown }),
      ),
    ],
  });
}
