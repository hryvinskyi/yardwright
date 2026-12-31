// @ts-check
/**
 * The files of an item and of its comments: a row of them, each shown large when it is pressed, and
 * the item's own with the ways to add more. A picture is shown as one and a text as text; anything
 * else is only downloaded.
 */

import { ChosenFiles, PickFiles } from './kanban-attach-view.js';
import { Block, Icon, When } from './kanban-parts.js';
import { LargePicture, Viewer } from './kanban-viewer.js';
import { h, useEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';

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
    return h('p', { class: 'dim', role: 'status' }, tr('Reading the file…'));
  }
  return read.text === null
    ? h('p', { class: 'dim', role: 'alert' }, tr('The file could not be read. Download it, or open it again.'))
    : h('pre', { class: 'mono', tabIndex: 0, 'aria-label': name }, read.text);
}

/** @param {{ kanban: Kanban, file: ItemFile }} props */
function Content({ kanban, file }) {
  if (file.picture) {
    return h(LargePicture, { href: file.href, name: file.name });
  }
  if (file.kind !== 'text') {
    return h('p', { class: 'dim' }, tr('This kind of file is not shown here. Download it to look inside.'));
  }
  return file.size > MOST_READ
    ? h('p', { class: 'dim' }, tr('This text is too long to show here. Download it to read it.'))
    : h(TextFile, { kanban, file });
}

/**
 * A file shown large, with who added it, and the way to remove it for whoever may.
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
  /** @param {ItemFile} file @returns {import('./kanban-viewer.js').Shown} */
  const large = (file) => ({
    key: String(file.id),
    opener: cardId(file.id),
    name: file.name,
    about: [`${file.sizeWords} · ${file.by.handle}, `, h(When, { at: file.at, now })],
    href: file.href,
    saveAs: file.name,
    actions: writable && file.mayRemove
      ? h('button', {
        type: 'button',
        class: 'btn',
        onClick: () => {
          close();
          kanban.ask('remove-file', item, String(file.id));
        },
      }, tr('Remove…'))
      : null,
    content: h(Content, { key: file.id, kanban, file }),
  });
  return h(Viewer, { all: files.map(large), first: large(first), ways: { before: tr('Previous file'), after: tr('Next file') }, goneWords: tr('This file was removed.'), close });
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
    title: tr('Files'),
    count: files.length === 0 ? null : String(files.length),
    action: writable ? h(PickFiles, { attaching, words: tr('Add files'), button }) : null,
    children: [
      h(FileRow, { kanban, item: item.id, files, writable, now }),
      writable ? h(ChosenFiles, { attaching, button, repeats: true }) : null,
      writable
        ? h('p', { class: 'hint' }, files.length === 0
          ? tr('Drop or paste files here, up to 10 MB each. Agents that work on the item read them too.')
          : tr('Drop or paste more here. Agents that work on the item read them too.'))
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
    ? h('p', { class: 'dim' }, tr('It is gone already.'))
    : [
      h('p', { class: 'dlg__item' }, file.name),
      h('p', { class: 'dim' }, tr('It goes for everybody. The history keeps its name, and who removed it and when.')),
      h('input', { type: 'hidden', name: 'file', value: pick }),
    ];
};
