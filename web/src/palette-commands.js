// @ts-check
/**
 * What the search palette can do beside finding: which of the things on offer answer what was typed.
 * Pure.
 */

/**
 * Something to do. `about` says what it is done to, `also` other words a person may look for it by,
 * `key` the key that does the same.
 * @typedef {{ label: string, about?: string, also?: string, key?: string, run: () => void }} Command
 */

/** How many are listed at once, to be looked over; typing finds the others. */
const LISTED = 10;

/** @param {string} text @returns {readonly string[]} */
const wordsOf = (text) => text.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter((word) => word !== '');

/** @param {readonly string[]} words @param {string} typed */
const hasWord = (words, typed) => words.some((word) => word.startsWith(typed));

/**
 * Those that answer what was typed, in their order, the ones whose label begins with it first; the
 * first of them all while nothing is typed. Each word typed begins a word of the command, and one at
 * least a word of what it does: a query that only names an item looks for that item.
 * @param {readonly Command[]} commands
 * @param {string} typed
 * @returns {readonly Command[]}
 */
export function matching(commands, typed) {
  const asked = wordsOf(typed);
  const [first] = asked;
  if (first === undefined) {
    return typed.trim() === '' ? commands.slice(0, LISTED) : [];
  }
  const found = commands.flatMap((command) => {
    const does = wordsOf(`${command.label} ${command.also ?? ''}`);
    const all = [...does, ...wordsOf(command.about ?? '')];
    return asked.every((word) => hasWord(all, word)) && asked.some((word) => hasWord(does, word))
      ? [{ command, begins: does[0]?.startsWith(first) === true }]
      : [];
  });
  return [...found.filter(({ begins }) => begins), ...found.filter(({ begins }) => !begins)]
    .slice(0, LISTED)
    .map(({ command }) => command);
}
