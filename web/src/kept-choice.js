// @ts-check
/**
 * A choice among a few that a person made in this browser, kept for all its tabs. In a browser that keeps
 * nothing for a page it is as if nobody chose.
 */

/**
 * @template {string} T
 * @typedef {object} KeptChoice
 * @property {() => T} chosen
 * @property {(choice: T) => boolean} choose keeps the choice; answers whether the browser could
 * @property {(listener: () => void) => () => void} subscribe tells when it was chosen, in another tab too
 */

/**
 * @template {string} T
 * @param {Window} win
 * @param {string} name what it is kept under
 * @param {readonly [T, ...T[]]} choices the first is what stands while nobody chose
 * @returns {KeptChoice<T>}
 */
export function keptChoice(win, name, choices) {
  /** @type {Set<() => void>} */
  const listeners = new Set();
  const tell = () => listeners.forEach((listener) => listener());

  win.addEventListener('storage', (event) => {
    if (event.key === name || event.key === null) {
      tell();
    }
  });

  return {
    chosen() {
      try {
        const kept = win.localStorage.getItem(name);
        return choices.find((choice) => choice === kept) ?? choices[0];
      } catch {
        return choices[0];
      }
    },

    choose(choice) {
      try {
        win.localStorage.setItem(name, choice);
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
