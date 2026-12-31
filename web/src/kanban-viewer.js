// @ts-check
/**
 * Something shown large, over the window of an item: a picture or anything else with a name, words
 * beside it and an address to save it from. The arrows go to those beside it.
 */

import { useCloseBeside } from './kanban-beside.js';
import { Icon } from './kanban-parts.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-parts.js').Children} Children */

/**
 * What is shown large.
 * @typedef {object} Shown
 * @property {string} key what tells it from the others
 * @property {string} opener the id of the element it opens from, which the focus goes back to
 * @property {string} name
 * @property {Children} about words beside its name
 * @property {string} href where it is read
 * @property {string} saveAs the name it is saved under
 * @property {Children} [actions] what else can be done with it
 * @property {Children} content
 */

/**
 * A picture as large as the place for it lets it be. One whose sides are known has its place before it
 * comes.
 * @param {{ href: string, name: string, sides?: { width: number, height: number } }} props
 */
export function LargePicture({ href, name, sides }) {
  const [broken, setBroken] = useState(false);
  return broken
    ? h('p', { class: 'dim', role: 'alert' }, tr('The picture could not be shown. Download it to look at it.'))
    : h('img', { ...sides, src: href, alt: name, draggable: false, onError: () => setBroken(true) });
}

/**
 * One of `all` shown large. `Escape`, the close button and a press beside it close it, and the focus
 * goes to what the one shown last opens from. One that is gone from `all` meanwhile stays shown, with
 * word of it, until the person goes on.
 * @param {{
 *   all: readonly Shown[],
 *   first: Shown,
 *   ways: { before: string, after: string },
 *   goneWords: string,
 *   close: () => void,
 * }} props `ways` name the buttons to the one before and the one after, and `goneWords` tell that the one shown is gone
 */
export function Viewer({ all, first, ways, goneWords, close }) {
  const box = useRef(/** @type {HTMLDialogElement | null} */ (null));
  const closing = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const [chosen, choose] = useState(first);
  const place = all.findIndex(({ key }) => key === chosen.key);
  const gone = place === -1;
  const shown = all[place] ?? chosen;
  const last = useRef(shown);
  last.current = shown;
  const beside = useCloseBeside(close);

  useLayoutEffect(() => {
    box.current?.showModal();
    closing.current?.focus();
    return () => {
      box.current?.close();
      document.getElementById(last.current.opener)?.focus();
    };
  }, []);

  /** @param {1 | -1} by */
  const step = (by) => {
    const from = gone && by === 1 ? -1 : gone ? 0 : place;
    const next = all[(from + by + all.length) % all.length];
    if (next !== undefined) {
      choose(next);
    }
  };
  const several = all.length > 1 || (gone && all.length > 0);
  return h(
    'dialog',
    {
      ref: box,
      class: 'viewer',
      'aria-labelledby': 'kb-viewer-name',
      onCancel: (/** @type {Event} */ event) => {
        event.preventDefault();
        close();
      },
      onKeyDown: (/** @type {KeyboardEvent} */ event) => {
        const by = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : null;
        if (by !== null && several) {
          event.preventDefault();
          step(by);
        }
      },
      ...beside,
    },
    h(
      'div',
      { class: 'viewer__top' },
      h(
        'div',
        { class: 'viewer__what', role: 'status' },
        h('b', { id: 'kb-viewer-name' }, shown.name),
        ' ',
        h('span', { class: 'faint' }, shown.about, gone || all.length === 1 ? null : ` · ${tr('{here} of {count}', { here: place + 1, count: all.length })}`),
        gone ? h('p', { class: 'form-error' }, goneWords) : null,
      ),
      h(
        'div',
        { class: 'acts' },
        several
          ? [
            h('button', { type: 'button', class: 'btn btn--icon', 'aria-label': ways.before, onClick: () => step(-1) }, h(Icon, { name: 'back' })),
            h('button', { type: 'button', class: 'btn btn--icon', 'aria-label': ways.after, onClick: () => step(1) }, h(Icon, { name: 'forward' })),
          ]
          : null,
        gone ? null : h('a', { class: 'btn', href: shown.href, download: shown.saveAs }, tr('Download')),
        gone ? null : shown.actions,
        h('button', { ref: closing, type: 'button', class: 'x', 'aria-label': tr('Close'), onClick: close }, '×'),
      ),
    ),
    h('div', { class: 'viewer__in' }, shown.content),
  );
}
