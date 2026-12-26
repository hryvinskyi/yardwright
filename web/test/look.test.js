import assert from 'node:assert/strict';
import { test } from 'node:test';

import { lookIn, pageLook } from '../src/look.js';

/** A browser whose tabs share the cookies and the channel, and whose system is dark or not. */
function browser({ dark = false } = {}) {
  /** @type {Map<string, string>} */
  const jar = new Map();
  /** @type {Set<{ hear: () => void }>} */
  const channels = new Set();
  const system = Object.assign(new EventTarget(), { matches: dark });
  const tab = () => {
    /** @type {Map<string, string>} */
    const root = new Map();
    const meta = { content: 'light dark' };
    const win = Object.assign(new EventTarget(), {
      document: {
        documentElement: {
          toggleAttribute: (/** @type {string} */ name, /** @type {boolean} */ is) => (is ? root.set(name, '') : root.delete(name)),
          setAttribute: (/** @type {string} */ name, /** @type {string} */ value) => root.set(name, value),
        },
        querySelector: () => ({ setAttribute: (/** @type {string} */ _name, /** @type {string} */ value) => { meta.content = value; } }),
        get cookie() {
          return [...jar].map(([name, value]) => `${name}=${value}`).join('; ');
        },
        set cookie(text) {
          const [pair = '', ...flags] = text.split('; ');
          const [name = '', value = ''] = pair.split('=');
          if (flags.includes('Max-Age=0')) {
            jar.delete(name);
          } else {
            jar.set(name, value);
          }
        },
      },
      matchMedia: () => system,
      BroadcastChannel: class {
        hear = () => {};
        constructor() { channels.add(this); }
        addEventListener(/** @type {string} */ _type, /** @type {() => void} */ listener) { this.hear = listener; }
        postMessage() { channels.forEach((other) => other !== this && other.hear()); }
      },
    });
    const look = pageLook(/** @type {Window & typeof globalThis} */ (/** @type {unknown} */ (win)));
    return { look, win, drawn: () => ({ ...Object.fromEntries(root), scheme: meta.content }) };
  };
  const turnSystem = (/** @type {boolean} */ isDark) => {
    system.matches = isDark;
    system.dispatchEvent(new Event('change'));
  };
  return { jar, tab, turnSystem };
}

test('a cookie names the colours only as light or dark, and the rail only as folded', () => {
  assert.deepEqual(lookIn('yw_theme=dark; yw_rail=folded'), { theme: 'dark', isRailFolded: true });
  assert.deepEqual(lookIn('yw_theme=light; yw_rail=1'), { theme: 'light', isRailFolded: false });
  assert.deepEqual(lookIn('yw_theme=sepia'), { theme: 'system', isRailFolded: false });
});

test('what a person chooses is drawn at once in every open tab, and kept for the pages to come', () => {
  const { jar, tab } = browser();
  const [here, beside] = [tab(), tab()];
  here.look.choose('dark');
  here.look.foldRail(true);
  for (const { look, drawn } of [here, beside]) {
    assert.deepEqual(drawn(), { 'data-theme': 'dark', 'data-rail': 'folded', scheme: 'dark' });
    assert.equal(look.isDark(), true);
  }
  assert.deepEqual([...jar], [['yw_theme', 'dark'], ['yw_rail', 'folded']]);

  beside.look.choose('system');
  beside.look.foldRail(false);
  assert.deepEqual([here.drawn(), beside.drawn()], [{ scheme: 'light dark' }, { scheme: 'light dark' }]);
  assert.equal(jar.size, 0);
});

test('the system decides the colours until the person does, and is followed while the page is open', () => {
  const { tab, turnSystem } = browser({ dark: false });
  const { look } = tab();
  let told = 0;
  look.subscribe(() => { told += 1; });
  turnSystem(true);
  assert.deepEqual([look.isDark(), told], [true, 1]);
  look.choose('light');
  assert.equal(look.isDark(), false);
});

test('a page the browser shows again from its memory is drawn as was chosen meanwhile', () => {
  const { jar, tab } = browser();
  const { win, drawn } = tab();
  jar.set('yw_theme', 'dark');
  win.dispatchEvent(Object.assign(new Event('pageshow'), { persisted: true }));
  assert.equal(drawn().scheme, 'dark');
});
