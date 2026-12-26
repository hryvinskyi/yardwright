// @ts-check
/**
 * The editors a file or a folder of this computer can be opened in from a page, each by the kind of
 * address it answers to, and which of them the person chose in this browser. Nobody is offered one they
 * did not choose: a page cannot tell which are installed.
 */

import { keptChoice } from './kept-choice.js';

/** @typedef {'none' | 'vscode' | 'cursor' | 'windsurf' | 'zed' | 'phpstorm' | 'idea'} EditorId */

/**
 * @typedef {object} Editor
 * @property {string} name
 * @property {(path: string, line: number | null) => string} linkTo the address that opens a file, at a
 *   line of it, or a folder
 */

/** @typedef {import('./kept-choice.js').KeptChoice<EditorId>} EditorChoice */

/** A path as it stands in an address. @param {string} path an absolute one */
const inAddress = (path) => path.split('/').map(encodeURIComponent).join('/');

/** An editor whose address goes on with the path itself. @param {string} name @param {string} scheme @returns {Editor} */
const byPath = (name, scheme) => ({
  name,
  linkTo: (path, line) => `${scheme}://file${inAddress(path)}${line === null ? '' : `:${line}`}`,
});

/** An editor whose address names the file in its query. @param {string} name @param {string} scheme @returns {Editor} */
const byQuery = (name, scheme) => ({
  name,
  linkTo: (path, line) => `${scheme}://open?file=${encodeURIComponent(path)}${line === null ? '' : `&line=${line}`}`,
});

/** @type {Readonly<Record<Exclude<EditorId, 'none'>, Editor>>} */
export const EDITORS = Object.freeze({
  vscode: byPath('VS Code', 'vscode'),
  cursor: byPath('Cursor', 'cursor'),
  windsurf: byPath('Windsurf', 'windsurf'),
  zed: byPath('Zed', 'zed'),
  phpstorm: byQuery('PhpStorm', 'phpstorm'),
  idea: byQuery('IntelliJ IDEA', 'idea'),
});

/** The editor of a choice; `null` where the person wants none. @param {EditorId} id @returns {Editor | null} */
export const editorOf = (id) => (id === 'none' ? null : EDITORS[id]);

/** Which editor the person of this browser works in. @param {Window} win @returns {EditorChoice} */
export const editorChoice = (win) => keptChoice(win, 'yw.editor', ['none', 'vscode', 'cursor', 'windsurf', 'zed', 'phpstorm', 'idea']);
