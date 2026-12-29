// @ts-check
/**
 * What the buttons and keys of writing put into a field of plain text: the marks of its bold, italic,
 * code and lists. A press says what to put in place of which part of the field and what is selected
 * after it, or by how much the field would be overfilled. Pure, so a test reaches it without a page.
 */

/**
 * What a field holds, with its selection. Its lines end with `\n`, and a `maxLength` of -1 is no limit.
 * @typedef {{ value: string, start: number, end: number, maxLength: number }} Field
 */

/**
 * @typedef {{ kind: 'put', from: number, to: number, words: string, start: number, end: number }
 *   | { kind: 'over', by: number }} Written
 */

/** Takes `cut` characters out at `at` and puts `put` there. @typedef {{ at: number, cut: number, put: string }} Edit */

/** A part of a value. @typedef {{ from: number, to: number }} Span */

/**
 * Words with marks around them: all of it is `from` to `to`, the words `open` to `shut`.
 * @typedef {Span & { open: number, shut: number }} Marked
 */

/** The indentation a line begins with, and the mark it has as an item of a list. */
const LINE = /^([ \t]*)((?:[-*+]|\d{1,9}[.)])[ \t]+)?/;

/**
 * All a line begins with that bold and italic stay behind: indentation, quote marks, a list mark with its
 * box, and a heading mark.
 */
const OPENING = /^[ \t]*(?:>[ \t]*)*(?:(?:[-*+]|\d{1,9}[.)])[ \t]+(?:\[[ xX]\][ \t]+)?)?(?:#{1,6}[ \t]+)?/;

/** A line that can open a fenced block, or close one when nothing but blanks follows its backticks. */
const FENCE = /^[ \t]*(`{3,})([^`]*)$/;

/**
 * Where a position stands once the edits are made. What is put at the position, or in place of what
 * stands there, comes before it when `after`, and behind it otherwise.
 * @param {readonly Edit[]} edits in the order of the value, none over another
 * @param {number} position
 * @param {boolean} after
 */
function moved(edits, position, after) {
  let shift = 0;
  for (const { at, cut, put } of edits) {
    if (position < at) {
      break;
    }
    if (position < at + cut || (cut === 0 && position === at)) {
      return at + shift + (after ? put.length : 0);
    }
    shift += put.length - cut;
  }
  return position + shift;
}

/**
 * The press that makes these edits. A field that holds too much already can still lose characters.
 * @param {Field} field
 * @param {readonly Edit[]} edits in the order of the value, none over another
 * @param {number} start of what is selected once they are made
 * @param {number} end
 * @returns {Written}
 */
function written({ value, maxLength }, edits, start, end) {
  const from = edits[0]?.at ?? 0;
  let to = from;
  let words = '';
  for (const { at, cut, put } of edits) {
    words += value.slice(to, at) + put;
    to = at + cut;
  }
  const length = value.length - (to - from) + words.length;
  if (maxLength >= 0 && length > maxLength && length > value.length) {
    return { kind: 'over', by: length - maxLength };
  }
  return { kind: 'put', from, to, words, start, end };
}

/**
 * What is left of a part of a value without the blanks and line breaks at its edges, if anything is.
 * @param {string} value
 * @param {number} from
 * @param {number} to
 * @returns {Span | null}
 */
function trimmed(value, from, to) {
  const held = value.slice(from, to);
  const words = held.trim();
  if (words === '') {
    return null;
  }
  const at = from + held.length - held.trimStart().length;
  return { from: at, to: at + words.length };
}

/** @param {string} value @param {number} position */
const lineStartOf = (value, position) => (position === 0 ? 0 : value.lastIndexOf('\n', position - 1) + 1);

/**
 * The lines a selection touches. One that ends where a line begins does not reach into that line.
 * @param {string} value
 * @param {number} start
 * @param {number} end
 */
function linesOf(value, start, end) {
  const last = end > start && value[end - 1] === '\n' ? end - 1 : end;
  const stop = value.indexOf('\n', last);
  let at = lineStartOf(value, start);
  return value.slice(at, stop === -1 ? value.length : stop).split('\n').map((text) => {
    const line = { at, text };
    at += text.length + 1;
    return line;
  });
}

/**
 * How many times `sign` stands right before a position.
 * @param {string} value
 * @param {number} position
 * @param {string} sign
 */
function runBefore(value, position, sign) {
  let from = position;
  while (from > 0 && value[from - 1] === sign) {
    from -= 1;
  }
  return position - from;
}

/**
 * How many times `sign` stands right after a position.
 * @param {string} value
 * @param {number} position
 * @param {string} sign
 */
function runAfter(value, position, sign) {
  let to = position;
  while (value[to] === sign) {
    to += 1;
  }
  return to - position;
}

/** A part of a value without the signs at its edges. @param {string} value @param {Span} span @param {string} sign */
function bare(value, { from, to }, sign) {
  const start = from + Math.min(runAfter(value, from, sign), to - from);
  return { from: start, to: to - Math.min(runBefore(value, to, sign), to - start) };
}

/**
 * What marks go around on each selected line: its words, without what the line begins with.
 * @param {Field} field
 * @returns {Span[]}
 */
function coresOf({ value, start, end }) {
  return linesOf(value, start, end).flatMap(({ at, text }) => {
    const words = at + (OPENING.exec(text)?.[0].length ?? 0);
    return trimmed(value, Math.max(start, words), Math.min(end, at + text.length)) ?? [];
  });
}

/** @param {Span} part @param {Span} whole */
const isWithin = (part, whole) => part.from >= whole.from && part.to <= whole.to;

/**
 * The spans of a mark made of stars on a line, each as its opening and its closing run. A mark opens before
 * a word and closes behind one, so a run with blanks on both sides is none, and neither is one without a
 * partner. Stars in a code span are a part of the code.
 * @param {string} value
 * @param {{ at: number, text: string }} line
 * @param {(stars: number) => boolean} isOn whether a run of that many stars has the mark
 */
function pairsOf(value, line, isOn) {
  const { at, text } = line;
  const code = spansOf(value, line);
  /** @type {[Span, Span][]} */
  const pairs = [];
  /** @type {Span | null} */
  let opening = null;
  for (const { 0: run, index } of text.matchAll(/\*+/g)) {
    const here = { from: at + index, to: at + index + run.length };
    if (!isOn(run.length) || code.some((span) => isWithin(here, span))) {
      continue;
    }
    if (opening !== null && /\S/.test(text.charAt(index - 1))) {
      pairs.push([opening, here]);
      opening = null;
    } else if (/\S/.test(text.charAt(index + run.length))) {
      opening = here;
    }
  }
  return pairs;
}

/**
 * The edits that make one span of a mark out of one line's selection: the marks of that kind inside it
 * come off, and it gets the mark at its edges. Where a span reaches out of the selection, the mark stands
 * on that side already.
 * @param {Span} core
 * @param {readonly [Span, Span][]} pairs the spans of the mark on its line
 * @param {string} mark
 * @returns {Edit[]}
 */
function joined(core, pairs, mark) {
  const before = pairs.some(([opening, closing]) => opening.to <= core.from && isWithin(closing, core));
  const behind = pairs.some(([opening, closing]) => isWithin(opening, core) && closing.from >= core.to);
  const cuts = pairs.flat()
    .filter((run) => isWithin(run, core))
    .map(({ from }) => ({ at: from, cut: mark.length, put: '' }));
  return [
    ...before ? [] : [{ at: core.from, cut: 0, put: mark }],
    ...cuts,
    ...behind ? [] : [{ at: core.to, cut: 0, put: mark }],
  ];
}

/**
 * A press of marks that repeat one sign. With no words selected the marks go around the caret, which
 * is at the end of what is selected.
 * @param {string} mark
 * @param {(signs: number) => boolean} isOn whether the mark is among that many signs on each side
 * @param {(value: string, line: { at: number, text: string }) => [Span, Span][]} spansOnLine the spans of
 * the mark on a line
 * @returns {(field: Field) => Written}
 */
function paired(mark, isOn, spansOnLine) {
  const sign = mark.charAt(0);
  return (field) => {
    const { value } = field;
    const caret = { from: field.end, to: field.end };
    const [first = caret, ...others] = coresOf(field);
    const found = [first, ...others].map((core) => {
      const words = bare(value, core, sign);
      const signs = Math.min(runBefore(value, words.from, sign), runAfter(value, words.to, sign));
      const pairs = linesOf(value, core.from, core.to).flatMap((line) => spansOnLine(value, line));
      const span = pairs.find(([opening, closing]) => opening.to <= words.from && words.to <= closing.from);
      // Marks around words that hold spans of their own are the edges of two spans, not of one.
      const beside = isOn(signs) && !pairs.flat().some((run) => isWithin(run, words));
      // What the marks on this line stand around, when the selection has the mark already.
      const marked = span ? { from: span[0].to, to: span[1].from } : beside ? words : null;
      return { core, pairs, marked };
    });
    // The marks come off only when every line has them; otherwise each line without them becomes one span.
    const edits = found.every(({ marked }) => marked !== null)
      ? found.flatMap(({ marked }) => (marked === null ? [] : [
        { at: marked.from - mark.length, cut: mark.length, put: '' },
        { at: marked.to, cut: mark.length, put: '' },
      ]))
      : found.filter(({ marked }) => marked === null).flatMap(({ core, pairs }) => joined(core, pairs, mark));
    const start = moved(edits, first.from, true);
    const end = first === caret ? start : moved(edits, (others.at(-1) ?? first).to, false);
    return written(field, edits, start, end);
  };
}

/**
 * The fenced blocks of a value that are closed.
 * @param {string} value
 */
function blocksOf(value) {
  /** @type {Marked[]} */
  const blocks = [];
  /** @type {{ from: number, open: number, ticks: number } | null} */
  let opened = null;
  for (const { at, text } of linesOf(value, 0, value.length)) {
    const [, ticks = '', rest = ''] = FENCE.exec(text) ?? [];
    if (opened === null) {
      opened = ticks === '' ? null : { from: at, open: at + text.length + 1, ticks: ticks.length };
    } else if (ticks.length >= opened.ticks && rest.trim() === '') {
      // With no line between them, the two fences are all there is to take off.
      blocks.push({ from: opened.from, open: opened.open, shut: Math.max(opened.open, at - 1), to: at + text.length });
      opened = null;
    }
  }
  return blocks;
}

/**
 * The code spans of a line: from a run of backticks to the next run of as many. One blank inside each
 * run belongs to the marks when the words have both.
 * @param {string} value
 * @param {{ at: number, text: string }} line
 */
function spansOf(value, { at, text }) {
  const runs = Array.from(text.matchAll(/`+/g), ({ 0: run, index }) => (
    { from: at + index, to: at + index + run.length }
  ));
  /** @type {Marked[]} */
  const spans = [];
  let taken = 0;
  runs.forEach((opening, one) => {
    if (opening.from < taken) {
      return;
    }
    const closing = runs.find((run, other) => other > one && run.to - run.from === opening.to - opening.from);
    if (closing === undefined) {
      return;
    }
    taken = closing.to;
    const held = value.slice(opening.to, closing.from);
    const blank = held.startsWith(' ') && held.endsWith(' ') && held.trim() !== '' ? 1 : 0;
    spans.push({ from: opening.from, open: opening.to + blank, shut: closing.from - blank, to: closing.to });
  });
  return spans;
}

/**
 * Whether a selection takes all the words inside some marks and nothing outside the marks.
 * @param {string} value
 * @param {Span} selected
 * @param {Marked} marked
 */
const isIn = (value, { from, to }, marked) => from >= marked.from && to <= marked.to
  && value.slice(marked.open, from).trim() === '' && value.slice(to, marked.shut).trim() === '';

/** @param {string} words */
const longestTicks = (words) => (words.match(/`+/g) ?? []).reduce((longest, run) => Math.max(longest, run.length), 0);

/** @param {Field} field @param {Span} core @param {Marked} marked the marks to take off @returns {Written} */
function unmarked(field, core, { from, open, shut, to }) {
  const edits = [{ at: from, cut: open - from, put: '' }, { at: shut, cut: to - shut, put: '' }];
  return written(field, edits, moved(edits, core.from, true), moved(edits, core.to, false));
}

/**
 * A code span around words of one line. Its backticks outnumber every run inside, and blanks keep them
 * apart from a backtick at an edge of the words.
 * @param {Field} field
 * @param {Span} core
 * @returns {Written}
 */
function spanned(field, core) {
  const held = field.value.slice(core.from, core.to);
  const ticks = '`'.repeat(longestTicks(held) + 1);
  const blank = held.startsWith('`') || held.endsWith('`') ? ' ' : '';
  const edits = [{ at: core.from, cut: 0, put: ticks + blank }, { at: core.to, cut: 0, put: blank + ticks }];
  return written(field, edits, moved(edits, core.from, true), moved(edits, core.to, false));
}

/**
 * A fenced block around words of several lines, with the fences on lines of their own.
 * @param {Field} field
 * @param {Span} core
 * @returns {Written}
 */
function fenced(field, core) {
  const { value } = field;
  const line = lineStartOf(value, core.from);
  // The indentation of its first line is a part of the code.
  const from = value.slice(line, core.from).trim() === '' ? line : core.from;
  const held = value.slice(from, core.to);
  const fence = '`'.repeat(Math.max(3, longestTicks(held) + 1));
  const head = `${from > 0 && value[from - 1] !== '\n' ? '\n' : ''}${fence}\n`;
  const tail = `\n${fence}${core.to < value.length && value[core.to] !== '\n' ? '\n' : ''}`;
  const start = from + head.length;
  return written(field, [{ at: from, cut: held.length, put: head + held + tail }], start, start + held.length);
}

/**
 * A press of bold or italic.
 * @param {string} mark
 * @param {(stars: number) => boolean} isOn
 */
const emphasis = (mark, isOn) => paired(mark, isOn, (value, line) => pairsOf(value, line, isOn));

// Only empty backticks come off at a caret: a code span around it stays.
const ticksAtCaret = paired('`', (ticks) => ticks > 0, () => []);

/** @param {Field} field @returns {Written} */
function code(field) {
  const { value, start, end } = field;
  const core = trimmed(value, start, end);
  if (core === null) {
    return ticksAtCaret(field);
  }
  const spans = linesOf(value, core.from, core.to).flatMap((line) => spansOf(value, line));
  const marked = [...blocksOf(value), ...spans].find((one) => isIn(value, core, one));
  if (marked !== undefined) {
    return unmarked(field, core, marked);
  }
  return value.slice(core.from, core.to).includes('\n') ? fenced(field, core) : spanned(field, core);
}

/**
 * A press of list marks, on the whole of every line the selection touches.
 * @param {(mark: string) => boolean} isOwn whether a line's mark is one of this list
 * @param {(index: number) => string} markOf the mark of the item at `index`
 * @returns {(field: Field) => Written}
 */
function listed(isOwn, markOf) {
  return (field) => {
    const { value, start, end } = field;
    const lines = linesOf(value, start, end).map(({ at, text }) => {
      const [, indent = '', mark = ''] = LINE.exec(text) ?? [];
      return { at: at + indent.length, mark, empty: text.trim() === '' };
    });
    // An empty line is no item among others; with no others it is where the first item gets written.
    const items = lines.filter(({ empty }) => !empty);
    const targets = items.length > 0 ? items : lines.slice(0, 1);
    const off = targets.every(({ mark }) => isOwn(mark));
    const edits = targets.map(({ at, mark }, index) => ({ at, cut: mark.length, put: off ? '' : markOf(index) }));
    // On an empty line the caret goes behind the mark, from wherever in the indentation it was.
    const least = items.length > 0 ? 0 : edits[0]?.at ?? 0;
    /** @param {number} position */
    const after = (position) => moved(edits, Math.max(position, least), true);
    return written(field, edits, after(start), after(end));
  };
}

/** @type {Readonly<Record<'bold' | 'italic' | 'code' | 'list' | 'numbered', (field: Field) => Written>>} */
export const MARKS = Object.freeze({
  // One star is italic and two are bold, so three are both.
  bold: emphasis('**', (stars) => stars >= 2),
  italic: emphasis('*', (stars) => stars % 2 === 1),
  code,
  list: listed((mark) => /^[-*+]/.test(mark), () => '- '),
  numbered: listed((mark) => /^\d/.test(mark), (index) => `${index + 1}. `),
});
