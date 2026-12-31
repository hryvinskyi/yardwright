// @ts-check
/** The commands of the search palette as its list shows them, above what the search found. */

import { trOf } from './translate.js';

/** @param {Document} doc @param {string} tag @param {string} name @param {string} text */
function part(doc, tag, name, text) {
  const element = doc.createElement(tag);
  element.className = name;
  element.textContent = text;
  return element;
}

/**
 * @param {Document} doc
 * @param {readonly import('./palette-commands.js').Command[]} commands
 * @param {(command: import('./palette-commands.js').Command) => void} run
 * @returns {readonly HTMLElement[]}
 */
export function commandRows(doc, commands, run) {
  if (commands.length === 0) {
    return [];
  }
  const rows = commands.map((command, at) => {
    const row = part(doc, 'div', 'pal__row', '');
    row.id = `command-${at}`;
    row.setAttribute('role', 'option');
    row.setAttribute('aria-selected', 'false');
    row.setAttribute('data-hit', '');
    const button = doc.createElement('button');
    button.type = 'button';
    button.tabIndex = -1;
    button.setAttribute('data-hit-run', '');
    button.append(part(doc, 'div', 't', command.label));
    if (command.about !== undefined) {
      button.append(part(doc, 'div', 'u', command.about));
    }
    button.addEventListener('click', () => run(command));
    row.append(button);
    if (command.key !== undefined) {
      const key = part(doc, 'kbd', '', command.key);
      key.setAttribute('aria-hidden', 'true');
      row.append(key);
    }
    return row;
  });
  return [part(doc, 'div', 'pal__grp label', trOf('a list of commands', 'Do')), ...rows];
}
