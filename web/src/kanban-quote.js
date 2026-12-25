// @ts-check
/**
 * Quotes in comments. A line that starts with `>` quotes somebody, here as in a terminal and on the
 * tracker, so a quote is plain text like the rest. Pure: it reads and writes text and draws nothing.
 */

/** @typedef {import('./kanban-references.js').LinkedText} LinkedText */

/** Lines of a comment that belong together: the writer's own, or what they quote. @typedef {{ quote: boolean, text: LinkedText }} Part */

/** The start of a line that quotes. */
const MARK = /^> ?/;

/** The most of a comment that is quoted, in characters: half of what a comment holds, so that an answer fits. */
const MOST_QUOTED = 1000;

const BREAK = Object.freeze({ text: '\n', link: null });

/**
 * A text as it was written, without its links.
 * @param {LinkedText} text
 * @returns {string}
 */
export const plainText = (text) => text.map((piece) => piece.text).join('');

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

/**
 * The lines of a text, each with its links.
 * @param {LinkedText} text
 * @returns {LinkedText[]}
 */
function linesOf(text) {
  /** @type {{ text: string, link: import('./kanban-references.js').Link | null }[][]} */
  const lines = [[]];
  for (const piece of text) {
    piece.text.split(/\r?\n/).forEach((words, at) => {
      if (at > 0) {
        lines.push([]);
      }
      if (words !== '') {
        lines.at(-1)?.push({ text: words, link: piece.link });
      }
    });
  }
  return lines;
}

/** @param {LinkedText} line */
const quotes = ([first]) => first !== undefined && first.link === null && MARK.test(first.text);

/** A line without the mark of a quote. @param {LinkedText} line @returns {LinkedText} */
const unmarked = ([first, ...rest]) => {
  const words = first?.text.replace(MARK, '') ?? '';
  return words === '' ? rest : [{ text: words, link: null }, ...rest];
};

/**
 * Lines as one text, without the empty ones around it; plain words that meet are one piece.
 * @param {readonly LinkedText[]} lines
 * @returns {LinkedText}
 */
function joined(lines) {
  const said = lines.flatMap((line, at) => (line.length > 0 ? [at] : []));
  /** @type {{ text: string, link: import('./kanban-references.js').Link | null }[]} */
  const text = [];
  lines.slice(said[0] ?? 0, (said.at(-1) ?? -1) + 1).flatMap((line, at) => (at === 0 ? line : [BREAK, ...line])).forEach((piece) => {
    const last = text.at(-1);
    if (last !== undefined && last.link === null && piece.link === null) {
      last.text += piece.text;
    } else {
      text.push({ ...piece });
    }
  });
  return text;
}

/**
 * The parts of a comment, in their order. One that holds nothing but the marks of a quote is shown as
 * it was written.
 * @param {LinkedText} text
 * @returns {readonly Part[]}
 */
export function parts(text) {
  /** @type {{ quote: boolean, lines: LinkedText[] }[]} */
  const groups = [];
  for (const line of linesOf(text)) {
    const quote = quotes(line);
    const last = groups.at(-1);
    if (last?.quote === quote) {
      last.lines.push(line);
    } else {
      groups.push({ quote, lines: [line] });
    }
  }
  const told = groups
    .map(({ quote, lines }) => ({ quote, text: joined(quote ? lines.map(unmarked) : lines) }))
    .filter((part) => part.text.length > 0);
  return told.length > 0 ? told : [{ quote: false, text }];
}
