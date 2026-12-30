// @ts-check
/**
 * The list of the keys that work on the page shown, in a window over it. It goes with `Escape`, as every
 * such window does.
 */

import { h, render } from './preact.js';
import { tr } from './translate.js';

/** Keys that do one thing, each as the names of what is pressed. @typedef {{ keys: readonly string[], words: string }} KeyRow */
/** @typedef {{ title: string, rows: readonly KeyRow[] }} KeyGroup */

/** @param {{ groups: readonly KeyGroup[] }} props */
const Keys = ({ groups }) => [
  h('header', { class: 'keys__head' }, h('h2', { id: 'keys-title' }, tr('Keys')), h('form', { method: 'dialog' }, h('button', { type: 'submit', class: 'btn btn--small' }, tr('Close')))),
  h('div', { class: 'keys__body' }, h('p', {}, h('a', { class: 'lnk lnk--help', href: '/ui/help' }, tr('Read the help'))), groups.map(({ title, rows }) => h(
    'section',
    { key: title },
    h('h3', { class: 'label' }, title),
    h('dl', {}, rows.map(({ keys, words }) => h('div', { key: words }, h('dt', {}, keys.map((key) => h('kbd', { key }, key))), h('dd', {}, words)))),
  ))),
];

/**
 * Shows the list until the person closes it; the browser gives the focus back to where it was. One that
 * is shown already stays the only one.
 * @param {Document} doc
 * @param {readonly KeyGroup[]} groups
 * @returns {void}
 */
export function showKeys(doc, groups) {
  if (doc.querySelector('dialog.keys') !== null) {
    return;
  }
  const dialog = doc.createElement('dialog');
  dialog.className = 'keys';
  dialog.setAttribute('aria-labelledby', 'keys-title');
  dialog.addEventListener('close', () => {
    render(null, dialog);
    dialog.remove();
  });
  dialog.addEventListener('click', (event) => {
    if (event.target === dialog) {
      dialog.close();
    }
  });
  doc.body.append(dialog);
  render(h(Keys, { groups }), dialog);
  dialog.showModal();
}
