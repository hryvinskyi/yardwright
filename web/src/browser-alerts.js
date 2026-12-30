// @ts-check
/**
 * Alerts the browser shows outside the page, and the sound that goes with them. What is told and when
 * is its caller's. Nothing is shown before the person asked for it, and the sound is asked for apart;
 * both choices last for this tab, so several open tabs do not ring at once.
 */

import { browserSound } from './browser-sound.js';
import { tr } from './translate.js';

const ALERTS = 'yw.question-notifications';
const SOUND = 'yw.alert-sound';

/**
 * @typedef {object} Alert
 * @property {string} title
 * @property {string} body
 * @property {string} tag its kind: an alert takes the place of the earlier one of its kind
 * @property {() => void} [open] what a press on it does, beside bringing this tab to the front
 */

/**
 * @typedef {object} AlertsState
 * @property {'unavailable' | 'refused' | 'off' | 'asking' | 'on'} alerts `unavailable` where the
 *   browser has none, `refused` when its settings keep them from this service, `asking` while the
 *   person answers it
 * @property {boolean} sound whether a sound goes with them
 * @property {string} note how they stand, in words; `''` when there is nothing to say
 */

/** @typedef {ReturnType<typeof browserAlerts>} BrowserAlerts */

/** @param {Window & typeof globalThis} win */
export function browserAlerts(win) {
  const Notice = win.Notification;
  /** The alerts that stand, by kind. @type {Map<string, Notification>} */
  const standing = new Map();
  /** @type {Set<() => void>} */
  const listeners = new Set();
  let asking = false;
  let message = '';

  /** @param {string} key */
  const chosen = (key) => {
    try {
      return win.sessionStorage.getItem(key) === 'on';
    } catch {
      // Without the tab's storage a page starts with both off.
      return false;
    }
  };
  let on = Notice?.permission === 'granted' && chosen(ALERTS);
  let sound = chosen(SOUND);

  const changed = () => listeners.forEach((listener) => listener());
  const speaker = browserSound(win, changed);

  /**
   * Keeps a choice for the pages this tab opens next, and says whether it could.
   * @param {string} key
   * @param {boolean} value
   */
  const keep = (key, value) => {
    try {
      if (value) {
        win.sessionStorage.setItem(key, 'on');
      } else {
        win.sessionStorage.removeItem(key);
      }
      return true;
    } catch {
      return false;
    }
  };

  /** @param {string} tag */
  const close = (tag) => {
    standing.get(tag)?.close();
    standing.delete(tag);
  };

  /** @param {boolean} value */
  const turn = (value) => {
    on = value;
    message = '';
    if (!keep(ALERTS, value)) {
      message = value ? tr('Alerts are on until you leave this page.') : tr('Alerts are off on this page.');
    }
    if (!value) {
      [...standing.keys()].forEach(close);
    }
  };

  /** @param {Alert} alert */
  const showOne = ({ title, body, tag, open }) => {
    close(tag);
    const notice = new Notice(title, { body, tag });
    standing.set(tag, notice);
    notice.onclick = () => {
      close(tag);
      win.focus();
      open?.();
    };
  };

  /** Whether alerts are shown: the person chose them, and the browser still allows them. */
  const active = () => on && Notice?.permission === 'granted';

  /** @returns {AlertsState['alerts']} */
  const stands = () => {
    if (!Notice) {
      return 'unavailable';
    }
    if (Notice.permission === 'denied') {
      return 'refused';
    }
    return asking ? 'asking' : active() ? 'on' : 'off';
  };

  /** @type {Readonly<Record<AlertsState['alerts'], () => string>>} */
  const notes = {
    unavailable: () => tr('Browser alerts are unavailable here.'),
    refused: () => tr('Allow notifications in your browser settings to receive alerts.'),
    off: () => message,
    asking: () => '',
    on: () => (sound && speaker.keptBack()
      ? tr('Your browser lets yw make no sound here until you press something on the page.')
      : message || tr('Alerts are on while this tab is open.')),
  };

  return {
    active,

    /** @returns {AlertsState} */
    state() {
      const alerts = stands();
      return { alerts, sound, note: notes[alerts]() };
    },

    /** @param {() => void} listener told when how they stand changed @returns {() => void} */
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },

    /** Turns alerts on, once the browser's own question is answered, or off. */
    async toggle() {
      if (!Notice || asking) {
        return;
      }
      if (active()) {
        turn(false);
        changed();
        return;
      }
      asking = true;
      message = '';
      changed();
      try {
        const permission = Notice.permission === 'default' ? await Notice.requestPermission() : Notice.permission;
        turn(permission === 'granted');
        if (permission === 'default') {
          message = tr('Browser alerts are still off.');
        }
      } catch {
        message = tr('This browser could not enable alerts.');
      } finally {
        asking = false;
      }
      changed();
    },

    /** Turns the sound that goes with alerts on, and plays it once, or off. */
    async toggleSound() {
      sound = !sound;
      keep(SOUND, sound);
      changed();
      if (sound) {
        await speaker.play();
      }
    },

    /** Takes back that the person wants alerts and the sound. */
    forget() {
      turn(false);
      sound = false;
      keep(SOUND, false);
      changed();
    },

    /**
     * Shows alerts, with one sound for all of them, when the person wants them.
     * @param {readonly Alert[]} alerts
     */
    show(alerts) {
      if (!active() || alerts.length === 0) {
        return;
      }
      try {
        alerts.forEach(showOne);
      } catch {
        turn(false);
        message = tr('This browser could not show an alert.');
        changed();
        return;
      }
      if (sound) {
        speaker.play().catch((error) => console.error('yw: the sound of an alert could not be played', error));
      }
    },

    close,
  };
}
