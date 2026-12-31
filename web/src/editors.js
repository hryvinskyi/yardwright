// @ts-check
/**
 * The editors a file or a folder can be opened in from a page, each by the kind of address it answers to,
 * and which of them the person chose in this browser. Nobody is offered one they did not choose: a page
 * cannot tell which are installed. An editor also opens what is on another computer, over SSH, where its
 * makers say by which address.
 */

import { addressBy, inAddress, patternFault } from './editor-pattern.js';
import { keptChoice, keptText } from './kept-choice.js';
import { isRecord } from './shape.js';
import { sshText } from './ssh-name.js';

/** @typedef {import('./ssh-name.js').SshName} SshName */
/** @typedef {'vscode' | 'cursor' | 'windsurf' | 'zed' | 'phpstorm' | 'idea'} KnownId */
/** @typedef {'none' | KnownId | 'own'} EditorId */

/**
 * The address that opens a file at a line of it, or, without a line, a folder.
 * @typedef {(path: string, line: number | null) => string} LinkTo
 */

/** @typedef {{ name: string, linkTo: LinkTo }} Editor */

/**
 * @typedef {object} EditorKind
 * @property {string} name
 * @property {LinkTo} linkTo on this computer
 * @property {(at: SshName) => LinkTo | null} linkOver on the computer of that name; `null` where no address
 *   of the editor leads there
 */

/** The editor the person names themselves. @typedef {{ name: string, pattern: string }} OwnEditor */

/** What an address ends with to name a line. @param {number | null} line */
const atLine = (line) => (line === null ? '' : `:${line}`);

/** An editor whose address goes on with the path itself. @param {string} scheme @returns {LinkTo} */
const byPath = (scheme) => (path, line) => `${scheme}://file${inAddress(path)}${atLine(line)}`;

/** An editor whose address names the file in its query. @param {string} scheme @returns {LinkTo} */
const byQuery = (scheme) => (path, line) => `${scheme}://open?file=${encodeURIComponent(path)}${line === null ? '' : `&line=${line}`}`;

/**
 * The remote address of VS Code and of what is made of it. It has no place for a port. Without a line it is
 * taken for a folder.
 * @param {string} scheme
 * @returns {EditorKind['linkOver']}
 */
const byRemote = (scheme) => ({ login, port }) => (port === null
  ? (path, line) => `${scheme}://vscode-remote/ssh-remote+${login}${inAddress(path)}${atLine(line)}`
  : null);

const nowhereElse = () => null;

/** @type {Readonly<Record<KnownId, EditorKind>>} */
export const EDITORS = Object.freeze({
  vscode: { name: 'VS Code', linkTo: byPath('vscode'), linkOver: byRemote('vscode') },
  cursor: { name: 'Cursor', linkTo: byPath('cursor'), linkOver: byRemote('cursor') },
  windsurf: { name: 'Windsurf', linkTo: byPath('windsurf'), linkOver: nowhereElse },
  zed: {
    name: 'Zed',
    linkTo: byPath('zed'),
    linkOver: (at) => (path, line) => `zed://ssh/${sshText(at)}${inAddress(path)}${atLine(line)}`,
  },
  phpstorm: { name: 'PhpStorm', linkTo: byQuery('phpstorm'), linkOver: nowhereElse },
  idea: { name: 'IntelliJ IDEA', linkTo: byQuery('idea'), linkOver: nowhereElse },
});

/** The names of the editors that open files on the computer of that name. @param {SshName} at */
export const editorsOver = (at) => Object.values(EDITORS).filter(({ linkOver }) => linkOver(at) !== null).map(({ name }) => name);

/** @param {OwnEditor} own @returns {EditorKind} */
const ownKind = ({ name, pattern }) => ({
  name,
  linkTo: (path, line) => addressBy(pattern, path, line),
  linkOver: nowhereElse,
});

/** What was kept of the person's own editor, if it can be used. @param {string | null} text @returns {OwnEditor | null} */
function readOwn(text) {
  try {
    const kept = JSON.parse(text ?? 'null');
    if (!isRecord(kept)) {
      return null;
    }
    const { name, pattern } = kept;
    return typeof name === 'string' && name !== '' && typeof pattern === 'string' && patternFault(pattern) === null ? { name, pattern } : null;
  } catch {
    return null;
  }
}

/**
 * @typedef {object} EditorChoice
 * @property {() => EditorId} chosen
 * @property {(id: EditorId) => boolean} choose answers whether the browser could keep it
 * @property {() => OwnEditor | null} own the one that the person named, chosen or not
 * @property {(own: OwnEditor) => boolean} keepOwn has it be the one chosen; answers whether the browser could
 *   keep it
 * @property {() => EditorKind | null} editor what files are opened in; `null` where the person wants none
 * @property {(listener: () => void) => () => void} subscribe
 */

/** Which editor the person of this browser works in. @param {Window} win @returns {EditorChoice} */
export function editorChoice(win) {
  const choice = keptChoice(win, 'yw.editor', ['none', 'vscode', 'cursor', 'windsurf', 'zed', 'phpstorm', 'idea', 'own']);
  const kept = keptText(win, 'yw.own-editor');
  const own = () => readOwn(kept.read());
  const chosen = () => {
    const id = choice.chosen();
    return id === 'own' && own() === null ? 'none' : id;
  };
  return {
    chosen,
    choose: choice.choose,
    own,
    keepOwn: ({ name, pattern }) => kept.keep(JSON.stringify({ name, pattern })) && choice.choose('own'),
    editor() {
      const id = chosen();
      if (id === 'own') {
        const named = own();
        return named === null ? null : ownKind(named);
      }
      return id === 'none' ? null : EDITORS[id];
    },
    subscribe(listener) {
      const leave = [choice, kept].map(({ subscribe }) => subscribe(listener));
      return () => leave.forEach((stop) => stop());
    },
  };
}
