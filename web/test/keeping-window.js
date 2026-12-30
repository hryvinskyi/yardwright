// @ts-check
/** A window of a browser that keeps texts, for what a page keeps there. */

/** @returns {{ win: Window, local: Pick<Storage, 'getItem' | 'setItem'> }} */
export function keepingWindow() {
  /** @type {Map<string, string>} */
  const kept = new Map();
  const local = {
    getItem: (/** @type {string} */ name) => kept.get(name) ?? null,
    setItem: (/** @type {string} */ name, /** @type {string} */ text) => {
      kept.set(name, text);
    },
  };
  const win = Object.assign(new EventTarget(), { localStorage: local });
  return { win: /** @type {Window} */ (/** @type {unknown} */ (win)), local };
}
