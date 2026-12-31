// @ts-check
/** A profile in a form of a machine, which the person folds and unfolds. */

import { idAt } from './machine-setup-fields.js';
import { h, useLayoutEffect, useState } from './preact.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */
/** @typedef {import('./machine-setup-fields.js').Beside} Beside */

/** Whether something is said at one of these places, or inside it. @param {Beside} filling @param {readonly string[]} places */
const isMarked = ({ says, refused }, places) => [...says.keys(), refused?.place ?? ''].some((said) => places.some((place) => said === place || said.startsWith(`${place}.`)));

/**
 * It unfolds by itself once something is said in it, and never folds so: the person may be typing there.
 * @param {{
 *   filling: Beside,
 *   place: string,
 *   holds: readonly string[],
 *   standing: unknown,
 *   isNew?: boolean,
 *   title: string,
 *   line: Children,
 *   children?: Children,
 * }} props `holds` are the places inside, `standing` what the file says, `isNew` whether the person began it
 *   here, and `line` tells what is inside while it is folded
 */
export function Fold({ filling, place, holds, standing, isNew = false, title, line, children }) {
  const [isOpen, setOpen] = useState(isNew);
  useLayoutEffect(() => {
    if (isMarked(filling, holds)) {
      setOpen(true);
    }
  }, [standing, filling.refused]);
  return h(
    'details',
    {
      class: 'setup__profile',
      open: isOpen,
      onToggle: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLDetailsElement) {
          setOpen(currentTarget.open);
        }
      },
    },
    h('summary', { id: idAt(filling, place) }, h('span', { class: 'setup__line' }, h('b', {}, title), line)),
    h('div', { class: 'setup__inside' }, children),
  );
}
