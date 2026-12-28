// @ts-check
/**
 * What a tab keeps for its person until it is closed or they sign out in it. Where a browser refuses to
 * keep anything, nothing is found there again and nothing fails.
 */

/** Where a browser keeps texts by name. @typedef {Pick<Storage, 'getItem' | 'setItem' | 'removeItem' | 'key' | 'length'>} Store */

/**
 * Texts kept by name.
 * @typedef {Pick<Storage, 'getItem' | 'setItem' | 'removeItem'> & { names(): readonly string[] }} Texts
 */

/**
 * The texts kept for one person, apart from those of whoever else signs in to the same tab.
 * @param {Store} store
 * @param {string} person what names them and nobody else, in whichever project they sign in to
 * @returns {Texts}
 */
export function ofPerson(store, person) {
  const mark = ` ${person}`;
  return {
    getItem: (name) => store.getItem(`${name}${mark}`),
    setItem: (name, text) => store.setItem(`${name}${mark}`, text),
    removeItem: (name) => store.removeItem(`${name}${mark}`),
    names: () => Array.from({ length: store.length }, (_, at) => store.key(at) ?? '')
      .filter((name) => name.endsWith(mark))
      .map((name) => name.slice(0, -mark.length)),
  };
}

/**
 * The people for whom something is kept by a name.
 * @param {() => Store} store throws where the browser refuses the page to keep anything
 * @param {string} name
 * @returns {readonly string[]}
 */
export function peopleWith(store, name) {
  try {
    const kept = store();
    return Array.from({ length: kept.length }, (_, at) => kept.key(at) ?? '')
      .filter((key) => key.startsWith(`${name} `))
      .map((key) => key.slice(name.length + 1));
  } catch {
    return [];
  }
}

/**
 * Reading and writing what is kept.
 * @param {() => Texts} texts throws where the browser refuses the page to keep anything
 */
export function tabKeep(texts) {
  /**
   * @template T
   * @param {(kept: Texts) => T} use
   * @param {T} otherwise
   * @returns {T}
   */
  const whereKept = (use, otherwise) => {
    try {
      return use(texts());
    } catch {
      return otherwise;
    }
  };
  return {
    /** @param {string} name */
    read: (name) => whereKept((kept) => kept.getItem(name), null),

    /** The names of what is kept that begin so. @param {string} start @returns {readonly string[]} */
    named: (start) => whereKept((kept) => kept.names().filter((name) => name.startsWith(start)), []),

    /** @param {string} name @param {string | null} text `null` to keep nothing there any more */
    write(name, text) {
      whereKept((kept) => (text === null ? kept.removeItem(name) : kept.setItem(name, text)), undefined);
    },
  };
}
