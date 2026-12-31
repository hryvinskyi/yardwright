// @ts-check
/**
 * Swaps a region of the page for the one of an answer while keeping the person's place: the new
 * region keeps the scroll position of the old one, and the focus that was inside the old one goes
 * back to the element of the new one that stands for it, scrolled as far as that one was. Whoever
 * holds an element of a region while the region is swapped finds the one that stands for it now.
 */

import { focusIndex } from './focus-return.js';
import { findRegion, swapRegion } from './region-on-page.js';

/** What the heading of a region is: the page's, or the one of the object an inspector shows. */
const HEADING = 'h1, [data-inspector-heading]';

/** A block of code in a formatted text, which the keys reach to scroll it. */
const CODE = 'pre[tabindex]';

/** What opens a part of the page that has an id, and the buttons that copy. */
const CONTROL = 'details[id] > summary, button[data-copy], button[data-copy-link]';

/**
 * What a control does: which part it opens, or what it copies; empty for any other element.
 * @param {Element} element
 * @returns {string}
 */
function control(element) {
  if (!element.matches(CONTROL)) {
    return '';
  }
  const copied = element.getAttribute('data-copy');
  return copied === null ? `${element.localName} ${element.parentElement?.id ?? ''}` : `copy ${copied}`;
}

/**
 * What an element is recognised by.
 * @param {Element} element
 * @returns {import('./focus-return.js').Identity}
 */
function identity(element) {
  return {
    id: element.id,
    href: element.getAttribute('href') ?? '',
    heading: element.matches(HEADING),
    code: element.matches(CODE) ? element.textContent ?? '' : '',
    control: control(element),
  };
}

/**
 * The element of `region` that stands for `was`, which was in the region it replaced; `null` when
 * none does.
 * @param {Element} was
 * @param {Element} region
 * @returns {HTMLElement | null}
 */
function counterpart(was, region) {
  const candidates = Array.from(region.querySelectorAll(`[id], a[href], ${HEADING}, ${CODE}, ${CONTROL}`));
  const target = candidates[focusIndex(identity(was), candidates.map(identity))];
  return target instanceof HTMLElement ? target : null;
}

/**
 * The element on the page that stands for `was`: itself while it is there, or else its counterpart
 * in the region that replaced the one it was in, or else the heading of that region; `null` when
 * there is none.
 * @param {ParentNode} scope holds the regions of the page
 * @param {Element} was
 * @returns {Element | null}
 */
export function standIn(scope, was) {
  if (was.isConnected) {
    return was;
  }
  const name = was.closest('[data-region]')?.getAttribute('data-region') ?? null;
  const region = name === null ? null : findRegion(scope, name);
  return region === null ? null : counterpart(was, region) ?? region.querySelector(HEADING);
}

/**
 * Swaps `current` for `incoming`, keeping its scroll position and the focus that was inside it.
 * @param {Element} current
 * @param {Element} incoming
 * @returns {Element} the region now in the page
 */
export function swapKeepingPlace(current, incoming) {
  const active = current.ownerDocument.activeElement;
  const was = active !== null && active !== current && current.contains(active) ? active : null;
  const { scrollTop, scrollLeft } = current;
  const across = was?.scrollLeft ?? 0;
  const next = swapRegion(current, incoming);
  next.scrollTop = scrollTop;
  next.scrollLeft = scrollLeft;
  const target = was === null ? null : counterpart(was, next);
  if (target !== null) {
    // A script shows the buttons that copy, and does so after the swap; a hidden one takes no focus.
    target.hidden = false;
    target.focus({ preventScroll: true });
    target.scrollLeft = across;
  }
  return next;
}
