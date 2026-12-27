import assert from 'node:assert/strict';
import { test } from 'node:test';
import { browserAlerts } from '../src/browser-alerts.js';

const READY = { title: 'A run is ready', body: 'Open the board.', tag: 'ready' };
const STOPPED = { title: 'A run stopped', body: 'Open the board.', tag: 'stopped' };

/**
 * A browser that shows alerts and plays sound, or plays none until the page was pressed.
 * @param {{ permission?: NotificationPermission, pressed?: boolean, kept?: Record<string, string> }} [given]
 */
function browser({ permission = 'granted', pressed = true, kept = {} } = {}) {
  /** @type {{ title: string, tag: string | undefined, closed: boolean }[]} */
  const shown = [];
  /** @type {Set<() => void>} */
  const presses = new Set();
  const page = { pressed, tones: 0 };
  class Notice {
    static permission = permission;
    static requestPermission = async () => {
      Notice.permission = 'granted';
      return Notice.permission;
    };
    constructor(/** @type {string} */ title, /** @type {NotificationOptions} */ { tag }) {
      this.told = { title, tag, closed: false };
      shown.push(this.told);
    }
    close() { this.told.closed = true; }
  }
  const node = () => ({
    connect: (/** @type {unknown} */ next) => next,
    frequency: { value: 0 },
    gain: { setValueAtTime() {}, exponentialRampToValueAtTime() {} },
    start: () => { page.tones += 1; },
    stop() {},
  });
  class AudioContext {
    currentTime = 0;
    destination = {};
    state = page.pressed ? 'running' : 'suspended';
    createOscillator = node;
    createGain = node;
    resume() {
      if (!page.pressed) {
        return new Promise(() => {});
      }
      this.state = 'running';
      return Promise.resolve();
    }
  }
  const store = new Map(Object.entries(kept));
  const win = {
    Notification: Notice,
    AudioContext,
    sessionStorage: {
      getItem: (/** @type {string} */ key) => store.get(key) ?? null,
      setItem: (/** @type {string} */ key, /** @type {string} */ value) => store.set(key, value),
      removeItem: (/** @type {string} */ key) => store.delete(key),
    },
    setTimeout: (/** @type {() => void} */ run) => setImmediate(run),
    addEventListener: (/** @type {string} */ _, /** @type {() => void} */ run) => presses.add(run),
    removeEventListener: (/** @type {string} */ _, /** @type {() => void} */ run) => presses.delete(run),
    focus() {},
  };
  return {
    alerts: browserAlerts(/** @type {Window & typeof globalThis} */ (/** @type {unknown} */ (win))),
    shown,
    page,
    kept: () => Object.fromEntries(store),
    permit: (/** @type {NotificationPermission} */ permission) => { Notice.permission = permission; },
    press() {
      page.pressed = true;
      presses.forEach((run) => run());
    },
  };
}

/** Lets what was begun come to its end. */
const settle = async () => {
  for (let turn = 0; turn < 4; turn += 1) {
    await new Promise((resolve) => setImmediate(resolve));
  }
};

const BOTH = { 'yw.question-notifications': 'on', 'yw.alert-sound': 'on' };

test('nothing is shown and nothing sounds before the person asked for it, and the sound is asked for apart', async () => {
  const { alerts, shown, page } = browser();
  alerts.show([READY]);
  assert.deepEqual([shown.length, page.tones], [0, 0]);
  await alerts.toggle();
  alerts.show([READY]);
  await settle();
  assert.deepEqual([shown.length, page.tones], [1, 0]);
  await alerts.toggleSound();
  const sample = page.tones;
  assert.ok(sample > 0, 'the person hears at once what they turned on');
  alerts.show([READY, STOPPED]);
  await settle();
  assert.deepEqual([shown.length, page.tones], [3, sample * 2]);
  await alerts.toggleSound();
  alerts.show([READY]);
  await settle();
  assert.equal(page.tones, sample * 2);
});

test('both choices last for the tab, and turning alerts off closes the ones that stand', async () => {
  const { alerts, shown, kept } = browser({ kept: BOTH });
  assert.deepEqual([alerts.state().alerts, alerts.state().sound], ['on', true]);
  alerts.show([READY, STOPPED]);
  alerts.close('ready');
  assert.deepEqual(shown.map(({ closed }) => closed), [true, false]);
  await alerts.toggle();
  assert.deepEqual(shown.map(({ closed }) => closed), [true, true]);
  assert.equal(alerts.active(), false);
  assert.deepEqual(kept(), { 'yw.alert-sound': 'on' });
});

test('an alert takes the place of the earlier one of its kind', () => {
  const { alerts, shown } = browser({ kept: BOTH });
  alerts.show([READY]);
  alerts.show([READY]);
  assert.deepEqual(shown.map(({ closed }) => closed), [true, false]);
});

test('a sound the browser keeps back is told in words, never played later, and goes with the next alert once the page was pressed', async () => {
  const { alerts, shown, page, press } = browser({ kept: BOTH, pressed: false });
  let told = 0;
  alerts.subscribe(() => { told += 1; });
  alerts.show([READY]);
  await settle();
  assert.deepEqual([shown.length, page.tones], [1, 0]);
  assert.match(alerts.state().note, /no sound .* press/);
  assert.ok(told > 0);
  press();
  await settle();
  assert.equal(page.tones, 0);
  assert.doesNotMatch(alerts.state().note, /sound/);
  alerts.show([READY]);
  await settle();
  assert.ok(page.tones > 0);
});

test('alerts the browser stopped allowing are told as off, and turning them on asks it again', async () => {
  const { alerts, shown, permit } = browser({ kept: BOTH });
  permit('default');
  assert.deepEqual([alerts.state().alerts, alerts.active()], ['off', false]);
  assert.doesNotMatch(alerts.state().note, /are on/);
  alerts.show([READY]);
  assert.equal(shown.length, 0);
  await alerts.toggle();
  alerts.show([READY]);
  assert.deepEqual([alerts.state().alerts, shown.length], ['on', 1]);
});

test('a browser that refuses alerts says what to change, and one that takes its consent back shows none', async () => {
  const refused = browser({ permission: 'denied', kept: BOTH });
  assert.equal(refused.alerts.state().alerts, 'refused');
  assert.match(refused.alerts.state().note, /browser settings/);
  await refused.alerts.toggle();
  refused.alerts.show([READY]);
  await settle();
  assert.deepEqual([refused.alerts.active(), refused.shown.length, refused.page.tones], [false, 0, 0]);
});
