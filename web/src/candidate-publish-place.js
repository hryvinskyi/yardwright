// @ts-check
/**
 * The element in which the server lets a person publish a proposal. It stands in a region that is replaced while the
 * person is at it, so what is drawn there is drawn into the one that the page has now, and the focus goes with it.
 */

import { publishableOf } from './candidate-publishing.js';
import { isFocusLost } from './focus-lost.js';
import { render } from './preact.js';

/** @typedef {import('./candidate-publishing.js').Publishable} Publishable */

/** Gives the focus to an element, when nothing else has it. @param {Element | null} to */
function giveLostFocus(to) {
  if (to instanceof HTMLElement && isFocusLost()) {
    to.focus({ preventScroll: true });
  }
}

/**
 * @param {HTMLElement} app the `.app` element
 */
export function publishPlace(app) {
  const leaving = new AbortController();
  /** @type {HTMLElement | null} */
  let element = null;
  /** @type {Publishable | null} */
  let publishable = null;
  /** Whether the focus is in it, or was when it was replaced. */
  let hasFocus = false;

  app.addEventListener('focusin', ({ target }) => {
    hasFocus = element !== null && target instanceof Node && element.contains(target);
  }, { signal: leaving.signal });
  // A browser may tell of the focus that goes with a replaced element too: only what is still there was left.
  app.addEventListener('focusout', () => queueMicrotask(() => {
    hasFocus &&= element !== null && (!element.isConnected || element.contains(document.activeElement));
  }), { signal: leaving.signal });

  return {
    /** What the page lets the person publish now. */
    shown: () => publishable,

    /** Finds the element that the page has now. */
    find() {
      const now = app.querySelector('[data-publish-here]');
      const before = element;
      element = now instanceof HTMLElement ? now : null;
      if (before !== null && before !== element) {
        render(null, before);
      }
      const proposal = publishable?.proposal;
      publishable = element === null ? null : publishableOf(element.dataset);
      if (hasFocus && publishable?.proposal !== proposal) {
        hasFocus = false;
        giveLostFocus(app.querySelector('[data-inspector-heading]'));
      }
    },

    /**
     * Draws into it, or hides it.
     * @param {import('./preact.js').ComponentChildren} drawn
     * @param {boolean} isReturning whether the focus comes back to it from a question that closed
     */
    draw(drawn, isReturning) {
      if (element === null) {
        return;
      }
      const took = hasFocus || isReturning;
      render(drawn, element);
      element.hidden = element.childElementCount === 0;
      if (!took) {
        return;
      }
      const button = element.querySelector('button');
      const says = element.querySelector('[role="status"]');
      // What is said there holds the focus only until the button is there again.
      if (button !== null && document.activeElement === says) {
        button.focus({ preventScroll: true });
      }
      giveLostFocus(button ?? says);
    },

    /** Takes away what was drawn. */
    leave() {
      leaving.abort();
      if (element !== null) {
        render(null, element);
      }
    },
  };
}
