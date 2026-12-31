// @ts-check
/** A change that a person asked for in a form or in a dialog, while it is on its way. */

import { isFocusLost } from './focus-lost.js';
import { useLayoutEffect, useRef, useState } from './preact.js';

/**
 * A change on its way, and why the last one was not made. What had the focus is locked meanwhile and
 * loses it: it comes back with an answer that leaves the form open.
 * @param {() => void} onMade
 */
export function useMaking(onMade) {
  const [busy, setBusy] = useState(false);
  const [why, setWhy] = useState('');
  const from = useRef(/** @type {Element | null} */ (null));
  useLayoutEffect(() => {
    if (!busy && from.current instanceof HTMLElement && isFocusLost()) {
      from.current.focus();
    }
  }, [busy]);
  /** @param {() => Promise<string>} change answers why it was not made; nothing when it was */
  const make = async (change) => {
    from.current = document.activeElement;
    setBusy(true);
    setWhy('');
    let refused = '';
    try {
      refused = await change();
    } finally {
      setBusy(false);
    }
    setWhy(refused);
    if (refused === '') {
      onMade();
    }
  };
  return { busy, why, make };
}
