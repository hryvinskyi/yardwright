// @ts-check
/**
 * A remark on a line a run changed: as it is kept until it is sent, and the form it is written in.
 */

import { filesOfRun } from './files-place.js';
import { isSameLine } from './kanban-remarks.js';
import { h, useLayoutEffect, useRef } from './preact.js';

/** @typedef {import('./kanban-remarks.js').Remark} Remark */

/**
 * The remarks of a run, and what a person does with them.
 * @typedef {object} Writing
 * @property {string} commit the commit the lines are of
 * @property {boolean} may whether a remark can be written now
 * @property {readonly Remark[]} remarks
 * @property {Remark | null} open the one whose form is open
 * @property {ReturnType<typeof import('./kanban-remark-box.js').createRemarkBox>} box
 * @property {string} run
 * @property {string | null} machine the one the run works on, where it is known
 */

/**
 * The form of a remark. It moves with its line when the run commits again, and the person who types in
 * it goes on where they were; one who is at something else stays there.
 * @param {{ remark: Remark, writing: Writing, back: () => void }} props `back` gives the focus to the line
 */
function Form({ remark, writing: { box, run, machine }, back }) {
  const field = useRef(/** @type {HTMLTextAreaElement | null} */ (null));
  useLayoutEffect(() => {
    const element = field.current;
    const caret = box.caret(run);
    if (element === null) {
      return undefined;
    }
    const typed = box.typed(run);
    if (element.value !== typed) {
      element.value = typed;
    }
    if (caret !== null) {
      element.focus();
      element.setSelectionRange(caret.start, caret.end);
    }
    return () => {
      const isIn = document.activeElement === element;
      box.hold(run, remark, isIn ? { start: element.selectionStart, end: element.selectionEnd } : null);
    };
  }, [remark]);
  const keep = () => {
    box.keep(run);
    back();
  };
  const leave = () => {
    box.leave(run);
    back();
  };
  /** @param {KeyboardEvent} event */
  const byKey = (event) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      // Nothing else closes with the form.
      event.stopPropagation();
      leave();
    }
  };
  return h(
    'form',
    {
      class: 'remark',
      onSubmit: (/** @type {Event} */ event) => {
        event.preventDefault();
        keep();
      },
      onKeyDown: byKey,
    },
    h('textarea', {
      ref: field,
      class: 'textarea',
      rows: 2,
      required: true,
      'data-sends': true,
      ...filesOfRun(run, machine),
      'aria-label': `Remark on line ${remark.line}`,
      placeholder: 'What should be different here?',
      defaultValue: box.typed(run),
      onInput: () => box.type(run, field.current?.value ?? ''),
    }),
    h(
      'div',
      { class: 'acts' },
      h('button', { type: 'submit', class: 'btn btn--pri' }, 'Keep the remark'),
      h('button', { type: 'button', class: 'btn', onClick: leave }, 'Cancel'),
    ),
  );
}

/**
 * A remark that is not sent yet, or its form while it is written.
 * @param {{ remark: Remark, writing: Writing, back?: () => void, where?: string }} props `where` names
 *   its line when that is not in sight
 */
export const RemarkView = ({ remark, writing, back = () => {}, where = '' }) => (writing.open !== null && isSameLine(writing.open, remark)
  ? h(Form, { remark: writing.open, writing, back })
  : h(
    'div',
    { class: 'remark remark--kept' },
    h(
      'div',
      {},
      where === '' ? null : h('p', { class: 'remark__where' }, `${where}: `, h('code', {}, remark.quote.trim())),
      h('p', {}, remark.text),
    ),
    h(
      'div',
      { class: 'acts' },
      writing.may ? h('button', { type: 'button', class: 'mini', onClick: () => writing.box.write(writing.run, remark) }, 'Change') : null,
      h('button', { type: 'button', class: 'mini', onClick: () => writing.box.drop(writing.run, [remark]) }, 'Remove'),
    ),
  ));

/**
 * The remarks to show on some files: those that are kept, and the one being written when it is new.
 * @param {Writing} writing
 * @param {(remark: Remark) => boolean} isThere
 */
export function shownOf({ remarks, open }, isThere) {
  const isNew = open !== null && !remarks.some((one) => isSameLine(one, open));
  return [...remarks, ...(isNew ? [open] : [])].filter(isThere);
}
