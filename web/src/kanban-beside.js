// @ts-check
/**
 * Closing a dialog by a press beside it.
 */

import { useRef } from './preact.js';

/**
 * Whether a press on a dialog falls on what lies behind it, outside its box; one on its scrollbar
 * does not.
 * @param {MouseEvent} event
 * @returns {boolean}
 */
function isBeside({ target, currentTarget, button, clientX, clientY }) {
  if (target !== currentTarget || button !== 0 || !(target instanceof HTMLDialogElement)) {
    return false;
  }
  const { left, right, top, bottom } = target.getBoundingClientRect();
  return clientX < left || clientX > right || clientY < top || clientY > bottom;
}

/**
 * Closing a dialog by a press beside it, one that both begins and ends there, so selecting text
 * never does. It closes on the click that ends the press: gone any sooner, it would leave the click
 * of a tap to whatever lies under the finger.
 * @param {() => void} close
 * @returns {{ onPointerDown: (event: PointerEvent) => void, onClick: (event: MouseEvent) => void }} for the dialog
 */
export function useCloseBeside(close) {
  const began = useRef(false);
  return {
    onPointerDown: (event) => {
      began.current = isBeside(event);
    },
    onClick: (event) => {
      if (began.current && isBeside(event)) {
        close();
      }
      began.current = false;
    },
  };
}
