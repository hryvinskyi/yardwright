import assert from 'node:assert/strict';
import { test } from 'node:test';
import { browserAlerts } from '../src/browser-alerts.js';
import { newQuestions, questionNotifications } from '../src/question-notifications.js';

test('refreshes, reordering and answers leave alerts quiet, a later turn does not', () => {
  const arrived = newQuestions();
  assert.equal(arrived(['a1', 'b1']), false);
  assert.equal(arrived(['b1', 'a1']), false);
  assert.equal(arrived(['b1']), false);
  assert.equal(arrived(['a2']), true);
  assert.equal(arrived(['a2']), false);
  assert.equal(arrived([]), false);
  assert.equal(arrived(['c1']), true);
});

test('notifications require an explicit click, carry no issue data and stop after opt-out', async () => {
  /** @type {string[]} */
  const shown = [];
  let asked = 0;
  let closed = 0;
  class Notice {
    static permission = 'default';
    static async requestPermission() {
      asked++;
      Notice.permission = 'granted';
      return 'granted';
    }
    constructor(/** @type {string} */ title, /** @type {NotificationOptions} */ options) {
      shown.push(JSON.stringify({title, options}));
    }
    close() { closed++; }
  }
  class Button { closest() { return this; } }
  const button = new Button();
  /** @type {() => Promise<void>} */
  let click = async () => { assert.fail('listener not installed'); };
  const doc = {
    querySelector: () => null,
    addEventListener(/** @type {string} */ type, /** @type {(event: object) => Promise<void>} */ handler) {
      if (type === 'click') click = () => handler({target: button});
    },
  };
  const win = { Notification: Notice, Element: Button, sessionStorage: new Map() };
  const page = /** @type {Window & typeof globalThis} */ (/** @type {unknown} */ (win));
  const alerts = browserAlerts(page);
  const questions = questionNotifications(/** @type {Document} */ (/** @type {unknown} */ (doc)), page, alerts);
  assert.equal(alerts.active(), false);
  questions.update([]);
  questions.update(['private-1']);
  assert.equal(asked, 0);
  assert.equal(shown.length, 0);
  await click();
  assert.equal(asked, 1);
  assert.equal(alerts.active(), true);
  questions.update(['private-1']);
  assert.equal(shown.length, 0);
  questions.update(['private-2']);
  assert.equal(shown.length, 1);
  assert.doesNotMatch(shown.join(''), /private/);
  await click();
  assert.equal(closed, 1);
  assert.equal(alerts.active(), false);
  questions.update(['private-3']);
  assert.equal(shown.length, 1);
});
