// @ts-check
/**
 * Quoting a comment in the next one. A line that starts with `>` quotes somebody, here as in a terminal
 * and on the tracker, so a quote is typed text like the rest. Pure.
 */

/** The most of a comment that is quoted, in characters: half of what a comment holds, so that an answer fits. */
const MOST_QUOTED = 1000;

/** @param {string} text @returns {string} */
function quoted(text) {
  const whole = text.trim().split(/\r?\n/).map((line) => `> ${line}`.trimEnd()).join('\n');
  const characters = Array.from(whole);
  return characters.length > MOST_QUOTED ? `${characters.slice(0, MOST_QUOTED - 1).join('').trimEnd()}…` : whole;
}

/**
 * What is typed with a quote put under it, and where the next words go.
 * @param {string} typed
 * @param {string} text what is quoted
 * @returns {{ text: string, caret: number }}
 */
export function withQuote(typed, text) {
  const above = typed.trimEnd();
  const whole = `${above === '' ? '' : `${above}\n\n`}${quoted(text)}\n\n`;
  return { text: whole, caret: whole.length };
}
