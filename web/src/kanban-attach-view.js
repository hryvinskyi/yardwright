// @ts-check
/**
 * The ways files come to a place of the board — picked, dropped on it or pasted into it — and the
 * list of those that are not attached yet.
 */

import { sizeText } from './kanban-attaching.js';
import { Icon } from './kanban-parts.js';
import { h, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-uploads.js').Attaching} Attaching */
/** @typedef {import('./kanban-attaching.js').Chosen} Chosen */

/** @param {FileList | undefined} files */
const listed = (files) => Array.from(files ?? [], (content) => ({ name: content.name, content }));

/** Whether files are dragged, and not a card or a text. @param {DragEvent} event */
const bringsFiles = ({ dataTransfer }) => dataTransfer?.types.includes('Files') === true;

/**
 * Keeps the browser from opening a file dropped beside a place that takes files: it would leave the
 * page, and what was typed on it.
 * @param {Document} document
 * @param {AbortSignal} signal ends it
 */
export function refuseDrops(document, signal) {
  document.addEventListener('dragover', (event) => {
    if (bringsFiles(event) && !event.defaultPrevented) {
      event.preventDefault();
      if (event.dataTransfer !== null) {
        event.dataTransfer.dropEffect = 'none';
      }
    }
  }, { signal });
  document.addEventListener('drop', (event) => {
    if (bringsFiles(event)) {
      event.preventDefault();
    }
  }, { signal });
}

/**
 * What an element needs to take files that are dropped on it or pasted into it, and whether some are
 * held over it. A paste of text goes on as one.
 * @param {Attaching | null} attaching `null` where nothing can be attached
 */
export function useDropZone(attaching) {
  const [over, setOver] = useState(false);
  if (attaching === null || attaching.locked) {
    return { over: false, takes: {} };
  }
  return {
    over,
    takes: {
      onDragOver: (/** @type {DragEvent} */ event) => {
        if (bringsFiles(event)) {
          event.preventDefault();
          setOver(true);
        }
      },
      onDragLeave: (/** @type {DragEvent} */ { currentTarget, relatedTarget }) => {
        if (!(currentTarget instanceof Node && relatedTarget instanceof Node && currentTarget.contains(relatedTarget))) {
          setOver(false);
        }
      },
      onDrop: (/** @type {DragEvent} */ event) => {
        setOver(false);
        if (bringsFiles(event)) {
          event.preventDefault();
          attaching.add(listed(event.dataTransfer?.files));
        }
      },
      onPaste: (/** @type {ClipboardEvent} */ event) => {
        const { clipboardData } = event;
        const text = clipboardData?.getData('text/plain') ?? '';
        if (attaching.paste({ text, files: Array.from(clipboardData?.files ?? []) })) {
          event.preventDefault();
        }
      },
    },
  };
}

/**
 * The button that lets a person pick files.
 * @param {{
 *   attaching: Attaching,
 *   words: string,
 *   button?: import('./preact.js').RefObject<HTMLButtonElement | null>,
 * }} props `button` is where the focus goes once a file was taken away
 */
export function PickFiles({ attaching, words, button }) {
  const field = useRef(/** @type {HTMLInputElement | null} */ (null));
  return h(
    'span',
    { class: 'attach' },
    h('input', {
      ref: field,
      type: 'file',
      multiple: true,
      hidden: true,
      disabled: attaching.locked,
      onChange: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLInputElement) {
          attaching.add(listed(currentTarget.files ?? undefined));
          currentTarget.value = '';
        }
      },
      // A picker closed without a choice says so to every element around the field, and a dialog would
      // take it as its own closing.
      onCancel: (/** @type {Event} */ event) => event.stopPropagation(),
    }),
    h('button', {
      ref: button,
      type: 'button',
      class: 'mini',
      disabled: attaching.locked,
      onClick: () => field.current?.click(),
    }, h(Icon, { name: 'clip' }), words),
  );
}

/**
 * How a chosen file stands, in words.
 * @type {Readonly<Record<Chosen['standing'], (going: boolean) => string>>}
 */
const STANDS = Object.freeze({
  waits: () => 'waits to be sent',
  sending: () => 'sending…',
  sent: (going) => (going ? 'sent' : 'waits to be sent'),
  refused: () => 'not sent',
});

/**
 * The files chosen for a place that it does not have yet, each with how it stands, and what is said of
 * those left out.
 * @param {{
 *   attaching: Attaching,
 *   button: import('./preact.js').RefObject<HTMLButtonElement | null>,
 *   repeats?: boolean,
 * }} props `repeats` is whether what did not arrive is sent again from here, and not with a form
 */
export const ChosenFiles = ({ attaching: { choice: { files, leftOut }, going, locked, take, again }, button, repeats = false }) => [
  files.length === 0 ? null : h('ul', { class: 'pending' }, files.map(({ key, name, content, standing, why }) => h(
    'li',
    { key },
    h('span', { class: 'pending__name' }, name),
    h('span', { class: 'faint' }, `${sizeText(content.size)} · ${STANDS[standing](going)}`),
    h('button', {
      type: 'button',
      class: 'x',
      'aria-label': `Take ${name} away`,
      disabled: locked || standing === 'sending' || (repeats && standing === 'sent'),
      onClick: () => {
        take(key);
        button.current?.focus();
      },
    }, '×'),
    why === '' ? null : h('span', { class: 'pending__why' }, why),
  ))),
  repeats && !going && files.length > 0
    ? h('div', { class: 'acts' }, h('button', { type: 'button', class: 'btn', onClick: again }, 'Send again'))
    : null,
  h('p', { class: 'form-stops', role: 'status' }, leftOut),
];
