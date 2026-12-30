// @ts-check
/**
 * What a person chose in this browser, kept for all its tabs. In a browser that keeps nothing for a page
 * it is as if nobody chose.
 */

/**
 * A text that a browser keeps under a name.
 * @typedef {object} KeptText
 * @property {() => string | null} read
 * @property {(text: string) => boolean} keep answers whether the browser could
 * @property {(listener: () => void) => () => void} subscribe tells when it was kept, in another tab too
 */

/**
 * @template {string} T
 * @typedef {object} KeptChoice
 * @property {() => T} chosen
 * @property {(choice: T) => boolean} choose keeps the choice; answers whether the browser could
 * @property {(listener: () => void) => () => void} subscribe tells when it was chosen, in another tab too
 */

/**
 * @param {Window} win
 * @param {`yw.${string}`} name what it is kept under
 * @returns {KeptText}
 */
export function keptText(win, name) {
  /** @type {Set<() => void>} */
  const listeners = new Set();
  const tell = () => listeners.forEach((listener) => listener());

  win.addEventListener('storage', (event) => {
    if (event.key === name || event.key === null) {
      tell();
    }
  });

  return {
    read() {
      try {
        return win.localStorage.getItem(name);
      } catch {
        return null;
      }
    },

    keep(text) {
      try {
        win.localStorage.setItem(name, text);
        return true;
      } catch {
        return false;
      } finally {
        tell();
      }
    },

    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

/**
 * A choice among a few.
 * @template {string} T
 * @param {Window} win
 * @param {`yw.${string}`} name what it is kept under
 * @param {readonly [T, ...T[]]} choices the first is what stands while nobody chose
 * @returns {KeptChoice<T>}
 */
export function keptChoice(win, name, choices) {
  const { read, keep, subscribe } = keptText(win, name);
  return {
    chosen() {
      const kept = read();
      return choices.find((choice) => choice === kept) ?? choices[0];
    },
    choose: keep,
    subscribe,
  };
}
