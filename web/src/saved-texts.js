// @ts-check
/**
 * The texts a person saved for themself to put into what they write, as the page knows them.
 */

import { list, record, text } from './shape.js';

/** A text and the name it is called by. @typedef {{ name: string, words: string }} SavedText */

/** @type {import('./shape.js').Parse<SavedText>} */
const savedText = (value, path) => {
  const { name, words } = record(value, path);
  return { name: text(name, `${path}.name`), words: text(words, `${path}.words`) };
};

/**
 * The person's texts, by name.
 * @param {unknown} body
 * @returns {readonly SavedText[]}
 * @throws {import('./shape.js').ContractError}
 */
export const parseTexts = (body) => list(savedText)(record(body, 'answer').texts, 'texts')
  .sort((one, other) => one.name.localeCompare(other.name));

/**
 * A name as a text is kept by: in small letters. A letter with its mark is one character where there is
 * one, however a keyboard writes it.
 * @param {string} name
 */
export const nameAsKept = (name) => name.normalize('NFC').toLowerCase();

/** How long what was read is taken for what there is, in milliseconds. */
const FRESH_MS = 30_000;

/** @typedef {ReturnType<typeof savedTexts>} SavedTexts */

/**
 * @param {object} deps
 * @param {() => Promise<import('./kanban-gateway.js').ReadOutcome<readonly SavedText[]>>} deps.read
 * @param {() => number} deps.now
 * @param {() => void} deps.onSignedOut
 */
export function savedTexts({ read, now, onSignedOut }) {
  /** @type {readonly SavedText[]} */
  let known = [];
  let readAt = Number.NEGATIVE_INFINITY;
  /** @type {Promise<void> | null} */
  let reading = null;

  const ask = async () => {
    const outcome = await read();
    if (outcome.kind === 'ok') {
      known = outcome.value;
      readAt = now();
    } else if (outcome.kind === 'signed-out') {
      onSignedOut();
    }
  };

  return {
    /** What was read last; none before the first answer. */
    known: () => known,

    /** Reads them again when that was too long ago. After a failure, what was known stands. */
    refresh() {
      if (reading === null && now() - readAt > FRESH_MS) {
        reading = ask().finally(() => { reading = null; });
      }
      return reading ?? Promise.resolve();
    },

    /** They can have changed since they were read: the next to ask reads them again. */
    outdated() {
      readAt = Number.NEGATIVE_INFINITY;
    },
  };
}
