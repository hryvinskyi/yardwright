// @ts-check
/** How the files on a machine of the person are opened from this browser. */

import { sshCommand } from './ssh-name.js';

/**
 * @typedef {object} FilesWay
 * @property {string | null} chosen the name of the editor the person chose
 * @property {import('./editors.js').Editor | null} editor that editor, where an address of it leads to the
 *   machine
 * @property {string | null} command what a terminal reaches the machine with; `null` where it is this computer
 */

/**
 * @param {Pick<import('./editors.js').EditorChoice, 'editor'>} editors
 * @param {Pick<import('./machine-places.js').MachinePlaces, 'at'>} places
 * @returns {(machine: string | null) => FilesWay} by the id of the machine, or `null` where it is not told
 */
export const filesWay = (editors, places) => (machine) => {
  const kind = editors.editor();
  const at = machine === null ? null : places.at(machine);
  const linkTo = kind === null ? null : at === null ? kind.linkTo : kind.linkOver(at);
  return {
    chosen: kind?.name ?? null,
    editor: kind === null || linkTo === null ? null : { name: kind.name, linkTo },
    command: at === null ? null : sshCommand(at),
  };
};
