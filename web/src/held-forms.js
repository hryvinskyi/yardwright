// @ts-check
/**
 * The forms a page was drawn with, which the browser itself sends and leaves the page for. While the server
 * is lost none goes: the browser would show an error of its own in place of the page, and what the person
 * wrote would go with it. A form that a script sends has no address, and is not held here.
 */

/**
 * Holds the forms of the page back while the server is lost. Nothing else hears of a form that is held.
 * @param {Document} doc
 * @param {{ isLost: () => boolean, onHeld: () => void }} deps
 */
export function holdForms(doc, { isLost, onHeld }) {
  doc.addEventListener('submit', (event) => {
    if (event.target instanceof HTMLFormElement && event.target.hasAttribute('action') && isLost()) {
      event.preventDefault();
      event.stopImmediatePropagation();
      onHeld();
    }
  }, { capture: true });
}
