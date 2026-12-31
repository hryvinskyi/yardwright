// @ts-check
/**
 * What a person chose to attach: which of the files they picked can go, what is said of the others,
 * and what a paste brings. Pure, so each rule is proven without a page.
 */

import { tr, trCount, trNumber } from './translate.js';

/** The largest file the server takes, in bytes. */
export const MOST_BYTES = 10 * 1024 * 1024;

/** The most files a comment may have. */
export const MOST_ON_NOTE = 10;

/** The most pictures that go with one message to an agent. */
export const MOST_WITH_WORDS = 10;

/** The kinds of picture an agent is shown, as a browser names them. */
export const PICTURE_KINDS = Object.freeze(['image/png', 'image/jpeg', 'image/gif', 'image/webp']);

const KB = 1024;
const MB = KB * KB;

/** A file as a person picked it. @typedef {{ name: string, content: Blob }} Picked */

/**
 * A file that was chosen and that the page does not show as attached yet.
 * @typedef {object} Chosen
 * @property {string} key by which the server knows the same sending when it is repeated
 * @property {string} name
 * @property {Blob} content
 * @property {'waits' | 'sending' | 'sent' | 'refused'} standing
 * @property {string | null} file the name the server knows it by, once it has it
 * @property {string} why it did not reach the server, when it did not
 */

/**
 * The files chosen for one place, and what is said of those left out the last time.
 * @typedef {{ files: readonly Chosen[], leftOut: string }} Choice
 */

/** @type {Readonly<Choice>} */
export const NOTHING_CHOSEN = Object.freeze({ files: [], leftOut: '' });

/**
 * A size as the server words it.
 * @param {number} bytes
 * @returns {string}
 */
export function sizeText(bytes) {
  if (bytes < KB) {
    return trCount('1 byte', '{count} bytes', bytes);
  }
  const tenths = Math.floor((bytes * 10) / MB);
  return bytes < MB
    ? tr('{size} KB', { size: Math.floor(bytes / KB) })
    : tr('{size} MB', { size: trNumber(tenths / 10, { maximumFractionDigits: 1 }) });
}

/**
 * Why a file cannot go, in words that follow its name; `null` when it can.
 * @param {Picked} picked
 * @returns {string | null}
 */
export function flawOf({ content: { size } }) {
  if (size > MOST_BYTES) {
    return tr('is larger than {size}', { size: sizeText(MOST_BYTES) });
  }
  return size === 0 ? tr('is empty') : null;
}

/**
 * Why a file cannot go as a picture. A browser names the kind by the ending of the name, and names none for
 * an ending it does not know; the server looks at what the file holds, and has the last word.
 * @param {Picked} picked
 * @returns {string | null}
 */
export const flawOfPicture = (picked) => {
  const { type } = picked.content;
  return flawOf(picked) ?? (type === '' || PICTURE_KINDS.includes(type) ? null : tr('is no PNG, JPEG, GIF or WebP'));
};

/**
 * The files chosen for a place once more are picked for it. One that cannot go is left out by name,
 * and the rest stay.
 * @param {Choice} choice
 * @param {readonly Picked[]} picked
 * @param {object} rules
 * @param {() => string} rules.newKey
 * @param {number} rules.most how many the place takes
 * @param {number} [rules.beside] how many of those it has already
 * @param {(picked: Picked) => string | null} [rules.flaw] why one cannot go
 * @returns {Choice}
 */
export function withPicked({ files }, picked, { newKey, most, beside = 0, flaw = flawOf }) {
  const flaws = picked.flatMap((one) => {
    const why = flaw(one);
    return why === null ? [] : [tr('{name} {why}.', { name: one.name, why })];
  });
  const fine = picked.filter((one) => flaw(one) === null);
  const room = Math.max(0, most - beside - files.length);
  const crowded = fine.slice(room).map(({ name }) => name);
  return {
    files: [
      ...files,
      ...fine.slice(0, room).map(({ name, content }) => /** @type {const} */ ({
        key: newKey(), name: name.normalize('NFC'), content, standing: 'waits', file: null, why: '',
      })),
    ],
    leftOut: [
      ...flaws,
      ...(crowded.length === 0 ? [] : [tr('{most} files are the most here, so {names} stayed out.', { most, names: crowded.join(', ') })]),
    ].join(' '),
  };
}

/** The names browsers give a picture that was copied and never had one. */
const NAMELESS = new Set(['', 'image.png']);

/** The endings of a pasted picture without a name, by its type. */
const ENDINGS = Object.freeze({ 'image/jpeg': 'jpg', 'image/gif': 'gif', 'image/webp': 'webp' });

/** @param {number} part */
const two = (part) => String(part).padStart(2, '0');

/** What a paste brings. @typedef {{ text: string, files: readonly File[] }} Pasted */

/**
 * The files a paste brings; none when it brings text. A copied part of a sheet or a page comes with a
 * picture of it, and means its text; files copied in a file manager come with their names as the text,
 * and mean the files.
 * @param {Pasted} pasted
 * @param {Date} at when, which names a picture that has no name
 * @returns {readonly Picked[]}
 */
export function pastedFiles({ text, files }, at) {
  const names = new Set(files.map(({ name }) => name));
  const lines = text.split(/[\r\n]+/).filter((line) => line.trim() !== '');
  if (lines.some((line) => !names.has(line.split('/').at(-1) ?? ''))) {
    return [];
  }
  const time = [at.getHours(), at.getMinutes(), at.getSeconds()].map(two).join('-');
  return files.map((content, order) => {
    if (lines.length > 0 || !NAMELESS.has(content.name)) {
      return { name: content.name, content };
    }
    const ending = Object.entries(ENDINGS).find(([type]) => type === content.type)?.[1] ?? 'png';
    return { name: `pasted-${time}${order === 0 ? '' : `-${order + 1}`}.${ending}`, content };
  });
}
