// @ts-check
/**
 * Telling the person, on every page, that an agent of theirs waits for an answer; and the button on
 * the page of their questions that turns the browser's alerts on.
 */

import { tr } from './translate.js';

const CONTROL = '[data-question-notifications]';
const TAG = 'yw-questions';

/**
 * Track only unanswered turns. A refreshed page establishes a baseline.
 * @returns {(keys: readonly string[]) => boolean}
 */
export function newQuestions() {
  /** @type {Set<string> | undefined} */
  let previous;
  return keys => {
    const known = previous;
    previous = new Set(keys);
    return known !== undefined && keys.some(key => !known.has(key));
  };
}

/**
 * @param {Document} doc
 * @param {Window & typeof globalThis} win
 * @param {import('./browser-alerts.js').BrowserAlerts} alerts
 */
export function questionNotifications(doc, win, alerts) {
  const arrived = newQuestions();

  function render() {
    const button = doc.querySelector(CONTROL);
    const status = doc.querySelector('[data-question-notification-status]');
    if (!button || !status) return;
    const { alerts: stand, note } = alerts.state();
    button.toggleAttribute('hidden', stand === 'unavailable' || stand === 'refused');
    button.toggleAttribute('disabled', stand === 'asking');
    button.textContent = stand === 'on' ? tr('Turn off browser alerts') : tr('Enable browser alerts');
    status.textContent = note;
  }

  function openQuestions() {
    const link = doc.querySelector('[data-questions-link]');
    if (link instanceof win.HTMLAnchorElement && link.origin === win.location.origin
      && win.location.pathname !== link.pathname) win.location.assign(link.href);
  }

  doc.addEventListener('click', async (event) => {
    if (event.target instanceof win.Element && event.target.closest(CONTROL)) await alerts.toggle();
  });
  alerts.subscribe(render);
  render();
  return {
    /** @param {readonly string[]} keys the turns that wait for an answer */
    update(keys) {
      const fresh = arrived(keys);
      if (keys.length === 0) alerts.close(TAG);
      if (fresh) {
        alerts.show([{
          title: tr('An agent needs your answer'), body: tr('Open your questions in yw.'), tag: TAG, open: openQuestions,
        }]);
      }
      render();
    },
  };
}
