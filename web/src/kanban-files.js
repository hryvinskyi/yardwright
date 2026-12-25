// @ts-check
/**
 * The files of an item and of its comments: a row of them, each shown large when it is pressed, and
 * the item's own with the ways to add more. A picture is shown as one and a text as text; anything
 * else is only downloaded.
 */

import { ChosenFiles, PickFiles } from './kanban-attach-view.js';
import { useCloseBeside } from './kanban-beside.js';
import { Block, Icon, When } from './kanban-parts.js';
import { h, useEffect, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-item.js').ItemFile} ItemFile */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/** The largest picture that is drawn small in a row, in bytes. A row would load all of them. */
const MOST_DRAWN = 1024 * 1024;

/** The longest text that is shown on the page, in bytes. */
const MOST_READ = 256 * 1024;

/** The longest ending of a name that is drawn in place of a picture. */
const LONGEST_ENDING = 4;

/** The element of a file in a row. @param {number} file */
const cardId = (file) => `kb-file-${file}`;

/** `csv` of `morning.csv`; `''` without one that says something. @param {string} name */
const endingOf = (name) => {
  const ending = name.split('.').slice(1).at(-1) ?? '';
  return ending.length > LONGEST_ENDING ? '' : ending;
};

/**
 * What a text file holds, read when it is shown.
 * @param {{ kanban: Kanban, file: ItemFile }} props
 */
function TextFile({ kanban, file: { href, name } }) {
  const [read, setRead] = useState(/** @type {{ text: string | null } | null} */ (null));
  useEffect(() => {
    const given = new AbortController();
    kanban.readText(href, given.signal).then(
      (text) => setRead({ text }),
      (error) => {
        if (!given.signal.aborted) {
          console.error('yw: a file could not be read', error);
          setRead({ text: null });
        }
      },
    );
    return () => given.abort();
  }, [href]);
  if (read === null) {
    return h('p', { class: 'dim', role: 'status' }, 'Reading the file…');
  }
  return read.text === null
    ? h('p', { class: 'dim', role: 'alert' }, 'The file could not be read. Download it, or open it again.')
    : h('pre', { class: 'mono', tabIndex: 0, 'aria-label': name }, read.text);
}

/** @param {{ file: ItemFile }} props */
function Picture({ file: { href, name } }) {
  const [broken, setBroken] = useState(false);
  return broken
    ? h('p', { class: 'dim', role: 'alert' }, 'The picture could not be shown. Download it to look at it.')
    : h('img', { src: href, alt: name, draggable: false, onError: () => setBroken(true) });
}

/** @param {{ kanban: Kanban, file: ItemFile }} props */
function Content({ kanban, file }) {
  if (file.picture) {
    return h(Picture, { file });
  }
  if (file.kind !== 'text') {
    return h('p', { class: 'dim' }, 'This kind of file is not shown here. Download it to look inside.');
  }
  return file.size > MOST_READ
    ? h('p', { class: 'dim' }, 'This text is too long to show here. Download it to read it.')
    : h(TextFile, { kanban, file });
}

/**
 * A file shown large, over the window; the arrows go to the files beside it. `Escape`, the close
 * button and a press beside it close it, and the focus goes to the file shown last. One that is
 * removed meanwhile stays shown, with word of it, until the person goes on.
 * @param {{
 *   kanban: Kanban,
 *   item: number,
 *   files: readonly ItemFile[],
 *   first: ItemFile,
 *   writable: boolean,
 *   now: Date,
 *   close: () => void,
 * }} props
 */
function FileViewer({ kanban, item, files, first, writable, now, close }) {
  const box = useRef(/** @type {HTMLDialogElement | null} */ (null));
  const closing = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const [shown, show] = useState(first);
  const last = useRef(shown);
  last.current = shown;
  const place = files.findIndex(({ id }) => id === shown.id);
  const gone = place === -1;
  const beside = useCloseBeside(close);

  useLayoutEffect(() => {
    box.current?.showModal();
    closing.current?.focus();
    return () => {
      box.current?.close();
      document.getElementById(cardId(last.current.id))?.focus();
    };
  }, []);

  /** @param {1 | -1} by */
  const step = (by) => {
    const from = gone && by === 1 ? -1 : gone ? 0 : place;
    const next = files[(from + by + files.length) % files.length];
    if (next !== undefined) {
      show(next);
    }
  };
  const several = files.length > 1 || (gone && files.length > 0);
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
        h('span', { class: 'faint' }, `${shown.sizeWords} · ${shown.by.handle}, `, h(When, { at: shown.at, now }), gone || files.length === 1 ? null : ` · ${place + 1} of ${files.length}`),
        gone ? h('p', { class: 'form-error' }, 'This file was removed.') : null,
      ),
      h(
        'div',
        { class: 'acts' },
        several
          ? [
            h('button', { type: 'button', class: 'btn btn--icon', 'aria-label': 'Previous file', onClick: () => step(-1) }, h(Icon, { name: 'back' })),
            h('button', { type: 'button', class: 'btn btn--icon', 'aria-label': 'Next file', onClick: () => step(1) }, h(Icon, { name: 'forward' })),
          ]
          : null,
        gone ? null : h('a', { class: 'btn', href: shown.href, download: shown.name }, 'Download'),
        writable && shown.mayRemove && !gone
          ? h('button', {
            type: 'button',
            class: 'btn',
            onClick: () => {
              close();
              kanban.ask('remove-file', item, String(shown.id));
            },
          }, 'Remove…')
          : null,
        h('button', { ref: closing, type: 'button', class: 'x', 'aria-label': 'Close', onClick: close }, '×'),
      ),
    ),
    h('div', { class: 'viewer__in' }, h(Content, { key: shown.id, kanban, file: shown })),
  );
}

/**
 * A file drawn small: a picture as it is; any other file, a picture too large to load with the rest,
 * and one that does not come, by the ending of its name.
 * @param {{ file: ItemFile }} props
 */
function Small({ file }) {
  const [lacking, setLacking] = useState(false);
  return file.picture && file.size <= MOST_DRAWN && !lacking
    ? h('img', { src: file.href, alt: '', loading: 'lazy', draggable: false, onError: () => setLacking(true) })
    : h('span', { class: 'filecard__kind mono', 'aria-hidden': 'true' }, endingOf(file.name) || h(Icon, { name: 'clip' }));
}

/**
 * Files in a row, each of which opens large.
 * @param {{
 *   kanban: Kanban,
 *   item: number,
 *   files: readonly ItemFile[],
 *   writable: boolean,
 *   now: Date,
 *   small?: boolean,
 * }} props
 */
export function FileRow({ kanban, item, files, writable, now, small = false }) {
  const [first, setFirst] = useState(/** @type {ItemFile | null} */ (null));
  return [
    files.length === 0 ? null : h('ul', { class: `filerow${small ? ' filerow--small' : ''}` }, files.map((file) => h(
      'li',
      { key: file.id },
      h(
        'button',
        { type: 'button', class: 'filecard', id: cardId(file.id), title: file.name, onClick: () => setFirst(file) },
        h(Small, { file }),
        h('span', { class: 'filecard__name' }, file.name),
        h('span', { class: 'faint' }, file.sizeWords),
      ),
    ))),
    first === null
      ? null
      : h(FileViewer, { kanban, item, files, first, writable, now, close: () => setFirst(null) }),
  ];
}

/**
 * The files of the item itself, with those on their way to it. Agents that work on the item read them.
 * @param {{
 *   kanban: Kanban,
 *   item: import('./kanban-item.js').Item,
 *   attaching: import('./kanban-uploads.js').Attaching,
 *   writable: boolean,
 *   now: Date,
 * }} props
 */
export function Files({ kanban, item, attaching, writable, now }) {
  const button = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const { files } = item;
  if (!writable && files.length === 0) {
    return null;
  }
  return h(Block, {
    title: 'Files',
    count: files.length === 0 ? null : String(files.length),
    action: writable ? h(PickFiles, { attaching, words: 'Add files', button }) : null,
    children: [
      h(FileRow, { kanban, item: item.id, files, writable, now }),
      writable ? h(ChosenFiles, { attaching, button, repeats: true }) : null,
      writable
        ? h('p', { class: 'hint' }, files.length === 0
          ? 'Drop or paste files here, up to 10 MB each. Agents that work on the item read them too.'
          : 'Drop or paste more here. Agents that work on the item read them too.')
        : null,
    ],
  });
}

/**
 * The question before a file is removed.
 * @param {import('./kanban-dialog.js').BodyProps} props
 */
export const RemoveFile = ({ item, pick }) => {
  const file = [...(item?.files ?? []), ...(item?.notes.flatMap((note) => note.files) ?? [])].find(({ id }) => String(id) === pick);
  return file === undefined
    ? h('p', { class: 'dim' }, 'It is gone already.')
    : [
      h('p', { class: 'dlg__item' }, file.name),
      h('p', { class: 'dim' }, 'It goes for everybody. The history keeps its name, and who removed it and when.'),
      h('input', { type: 'hidden', name: 'file', value: pick }),
    ];
};
