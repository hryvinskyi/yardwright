// @ts-check
/**
 * What a button of the settings opens in its own place. The focus goes into it, and back to the button
 * once it is closed.
 */

import { h, useLayoutEffect, useRef, useState } from './preact.js';

/**
 * @param {object} props
 * @param {string} props.button
 * @param {string} props.name what is opened, for who does not see it
 * @param {string} [props.label] the button for who does not see what it stands beside
 * @param {boolean} [props.isSmall]
 * @param {() => void} [props.onOpen]
 * @param {(close: () => void) => import('./preact.js').ComponentChildren} props.shown
 */
export function Opened({ button, name, label, isSmall = false, onOpen, shown }) {
  const [isOpen, setOpen] = useState(false);
  const opener = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const group = useRef(/** @type {HTMLDivElement | null} */ (null));
  const turned = useRef(false);
  useLayoutEffect(() => {
    if (turned.current) {
      (isOpen ? group.current : opener.current)?.focus();
    }
  }, [isOpen]);
  /** @param {boolean} opens */
  const turn = (opens) => {
    turned.current = true;
    setOpen(opens);
  };
  const open = () => {
    onOpen?.();
    turn(true);
  };
  return isOpen
    ? h('div', { class: 'settings__one', ref: group, role: 'group', tabIndex: -1, 'aria-label': name }, shown(() => turn(false)))
    : h('button', { type: 'button', class: isSmall ? 'btn btn--small' : 'btn', ref: opener, 'aria-label': label, onClick: open }, button);
}
