// @ts-check
/** What an agent at work does now, in words: a command and a file as it names them, the rest as a sentence. Pure. */

import { tr } from './translate.js';

/** @typedef {import('./kanban-entries.js').Call | import('./kanban-entries.js').HelperEntry} Under what goes on */

/** The kinds of call that name a command, a path or a pattern. @type {ReadonlySet<import('./kanban-steps.js').ToolKind>} */
const LITERAL = new Set(/** @type {const} */ (['read', 'search', 'edit', 'run']));

/**
 * @param {Under | null} on the call or the helper that goes on; `null` while the agent thinks
 * @returns {{ words: string, literal: boolean }} `literal` when the words are to be read letter by letter
 */
export function doingWords(on) {
  if (on === null) {
    return { words: tr('Thinks about the next step'), literal: false };
  }
  return on.kind === 'helper'
    ? { words: tr('Waits for its helper: {title}', { title: on.title }), literal: false }
    : { words: on.title, literal: LITERAL.has(on.does) };
}
