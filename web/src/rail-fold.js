// @ts-check
/**
 * The two buttons that fold the rail to a strip and show it whole. One of them is in sight at a time.
 * Whoever folds the rail or shows it, the focus of what goes out of sight with that goes to the button
 * then in sight.
 */

/**
 * @param {Element} app the `.app` element
 * @param {Pick<import('./look.js').PageLook, 'foldRail' | 'subscribe'>} look
 * @returns {void}
 */
export function mountRailFold(app, look) {
  app.addEventListener('click', (event) => {
    const pressed = event.target instanceof Element ? event.target.closest('[data-rail-fold]') : null;
    if (pressed !== null) {
      look.foldRail(pressed.getAttribute('data-rail-fold') === 'folded');
    }
  });
  look.subscribe(() => {
    const had = app.ownerDocument.activeElement;
    if (had === null || had.closest('.rail') === null || had.checkVisibility()) {
      return;
    }
    const shown = Array.from(app.querySelectorAll('[data-rail-fold]')).find((button) => button.checkVisibility());
    if (shown instanceof HTMLElement) {
      shown.focus();
    }
  });
}
