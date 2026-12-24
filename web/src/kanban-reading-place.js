// @ts-check
/**
 * The place a person reads at in a list that grows at both of its ends: new steps come below it and
 * older ones above it, and neither moves what is in sight.
 */

import { useLayoutEffect, useRef, useState } from './preact.js';

/** How near the end of the steps counts as being at it, in pixels. */
const NEAR_END = 60;

/** Whether a person is selecting text, which must not move under them. */
const isSelecting = () => document.getSelection()?.isCollapsed === false;

/**
 * Keeps the place a person reads at: the end while it is in sight, however the steps and the window
 * around them change their size, and otherwise the same step when older ones come before it.
 * @param {number} newest the number of the last step read
 * @param {(box: HTMLElement) => void} fill asks for older steps when those there are leave room
 * @returns {{
 *   box: { current: HTMLDivElement | null },
 *   below: boolean,
 *   onScroll: () => void,
 *   toEnd: () => void,
 *   stay: () => void,
 * }} the element that scrolls, whether steps came below what is in sight, and what a person does
 */
export function useReadingPlace(newest, fill) {
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  const atEnd = useRef(true);
  const lastTop = useRef(0);
  const known = useRef({ newest: 0, first: /** @type {{ seq: string, top: number } | null} */ (null) });
  const [below, setBelow] = useState(false);
  const settle = (/** @type {HTMLElement} */ element) => {
    if (atEnd.current && !isSelecting()) {
      element.scrollTop = element.scrollHeight;
      lastTop.current = element.scrollTop;
    }
    fill(element);
  };
  const settling = useRef(settle);
  settling.current = settle;

  useLayoutEffect(() => {
    const element = box.current;
    if (element === null) {
      return undefined;
    }
    const sized = new ResizeObserver(() => settling.current(element));
    [element, ...element.children].forEach((part) => sized.observe(part));
    return () => sized.disconnect();
  }, []);

  useLayoutEffect(() => {
    const element = box.current;
    if (element === null) {
      return;
    }
    const { first, newest: before } = known.current;
    const top = element.querySelector('[data-seq]');
    if (!atEnd.current && first !== null && top instanceof HTMLElement && top.dataset.seq !== first.seq) {
      const held = element.querySelector(`[data-seq="${first.seq}"]`);
      element.scrollTop += held instanceof HTMLElement ? held.offsetTop - first.top : 0;
    }
    if (newest > before && !atEnd.current) {
      setBelow(true);
    }
    known.current = {
      newest,
      first: top instanceof HTMLElement ? { seq: top.dataset.seq ?? '', top: top.offsetTop } : null,
    };
    settle(element);
  });

  // The steps may grow between a move to their end and the event that tells of it: only a move up
  // leaves the end.
  const onScroll = () => {
    const element = box.current;
    if (element !== null) {
      const { scrollTop, scrollHeight, clientHeight } = element;
      if (scrollHeight - scrollTop - clientHeight < NEAR_END) {
        atEnd.current = true;
        setBelow(false);
      } else if (scrollTop < lastTop.current) {
        atEnd.current = false;
      }
      lastTop.current = scrollTop;
      fill(element);
    }
  };
  return {
    box,
    below,
    onScroll,
    toEnd: () => {
      if (box.current !== null) {
        box.current.scrollTop = box.current.scrollHeight;
        onScroll();
      }
    },
    stay: () => {
      atEnd.current = false;
    },
  };
}
