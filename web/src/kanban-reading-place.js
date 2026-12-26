// @ts-check
/**
 * The place a person reads at in a list that grows at both of its ends: what is new comes below it and
 * what is older above it, and neither moves what is in sight. Nor does it when the oldest leaves.
 */

import { useLayoutEffect, useRef, useState } from './preact.js';

/** How near the end of the steps counts as being at it, in pixels. */
const NEAR_END = 60;

/** How much of what stands above a step stays in sight when a person goes to it, in pixels. */
const ABOVE = 12;

/** An entry of the list, and where it stood. @typedef {{ seq: string, top: number }} Known */

/** The first and the last entry of the list. @param {HTMLElement} box @returns {readonly Known[]} */
const endsIn = (box) => {
  const entries = box.querySelectorAll('[data-seq]');
  return [entries[0], entries[entries.length - 1]].flatMap((entry) => (
    entry instanceof HTMLElement ? [{ seq: entry.dataset.seq ?? '', top: entry.offsetTop }] : []
  ));
};

/** How far the first of the entries that is still there went from where it stood. @param {HTMLElement} box @param {readonly Known[]} entries */
function movedBy(box, entries) {
  for (const { seq, top } of entries) {
    const entry = box.querySelector(`[data-seq="${seq}"]`);
    if (entry instanceof HTMLElement) {
      return entry.offsetTop - top;
    }
  }
  return 0;
}

/** Whether a person is selecting text, which must not move under them. */
const isSelecting = () => document.getSelection()?.isCollapsed === false;

/**
 * Keeps the place a person reads at: the end while it is in sight, however the steps and the window
 * around them change their size, and otherwise the same step when older ones come before it.
 * @param {number} newest the number of the last step read
 * @param {{ fill?: (box: HTMLElement) => void, onLeave?: (above: boolean) => void }} told `fill` asks for
 *   older steps when those there are leave room; `onLeave` hears that the person reads above the end, or
 *   is at it again
 * @returns {{
 *   box: { current: HTMLDivElement | null },
 *   below: boolean,
 *   onScroll: () => void,
 *   toEnd: () => void,
 *   stay: () => void,
 *   at: number | null,
 *   goAmong: (seqs: readonly number[], way: 'before' | 'after') => void,
 * }} the element that scrolls, whether steps came below what is in sight, what a person does, and the
 *   step they went to, until they scroll away from it
 */
export function useReadingPlace(newest, { fill = () => {}, onLeave = () => {} }) {
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  const atEnd = useRef(true);
  const lastTop = useRef(0);
  const known = useRef({ newest: 0, ends: /** @type {readonly Known[]} */ ([]) });
  const [below, setBelow] = useState(false);
  const [at, setAt] = useState(/** @type {number | null} */ (null));
  const wentTo = useRef(0);
  const setAtEnd = (/** @type {boolean} */ is) => {
    if (atEnd.current !== is) {
      atEnd.current = is;
      onLeave(!is);
    }
  };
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
    const { ends, newest: before } = known.current;
    const now = endsIn(element);
    if (!atEnd.current && now[0]?.seq !== ends[0]?.seq) {
      const isThere = element.scrollTop === wentTo.current;
      element.scrollTop += movedBy(element, ends);
      wentTo.current = isThere ? element.scrollTop : wentTo.current;
    }
    if (newest > before && !atEnd.current) {
      setBelow(true);
    }
    known.current = { newest, ends: now };
    settle(element);
  });

  // The steps may grow between a move to their end and the event that tells of it: only a move up
  // leaves the end.
  const onScroll = () => {
    const element = box.current;
    if (element !== null) {
      const { scrollTop, scrollHeight, clientHeight } = element;
      if (scrollTop !== wentTo.current) {
        setAt(null);
      }
      if (scrollHeight - scrollTop - clientHeight < NEAR_END) {
        setAtEnd(true);
        setBelow(false);
      } else if (scrollTop < lastTop.current) {
        setAtEnd(false);
      }
      lastTop.current = scrollTop;
      fill(element);
    }
  };
  const toEnd = () => {
    if (box.current !== null) {
      box.current.scrollTop = box.current.scrollHeight;
      onScroll();
    }
  };
  /**
   * Goes to the step of `seqs` before or after the one gone to last, or before or after what is in
   * sight; past the first and the last of them, to the start and to the end.
   * @param {readonly number[]} seqs
   * @param {'before' | 'after'} way
   */
  const goAmong = (seqs, way) => {
    const element = box.current;
    if (element === null) {
      return;
    }
    const steps = seqs.flatMap((seq) => {
      const step = element.querySelector(`[data-seq="${seq}"]`);
      return step instanceof HTMLElement ? [{ seq, top: step.offsetTop }] : [];
    });
    const last = steps.findIndex(({ seq }) => seq === at);
    const { scrollTop } = element;
    const next = way === 'before'
      ? steps.slice(0, last === -1 ? undefined : last).filter(({ top }) => last !== -1 || top < scrollTop).at(-1)
      : steps.slice(last + 1).find(({ top }) => last !== -1 || top > scrollTop + ABOVE);
    setAt(next?.seq ?? null);
    if (next === undefined && way === 'after') {
      toEnd();
      return;
    }
    setAtEnd(false);
    element.scrollTop = next === undefined ? 0 : next.top - ABOVE;
    wentTo.current = element.scrollTop;
    if (element.scrollTop === scrollTop) {
      // Nothing moved, so no event tells whether this is the end.
      onScroll();
    }
  };
  return {
    box,
    at,
    goAmong,
    below,
    onScroll,
    toEnd,
    stay: () => setAtEnd(false),
  };
}
