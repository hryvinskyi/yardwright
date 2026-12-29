// @ts-check
/**
 * A text people and agents typed, read as blocks and marks: a subset of Markdown. What is not
 * understood stays as typed, HTML and its comments too, because an agent reads them and so a person
 * has to see them. The text is not trusted: its marks give no more than the kinds below, an address
 * leads out of this service or is no link, and no text makes the reading slow or the blocks deep.
 * Pure: it draws nothing.
 */

import { spansIn } from './formatted-words.js';

/** @typedef {import('./kanban-references.js').LinkedText} LinkedText */
/** @typedef {import('./formatted-words.js').Span} Span */
/** @typedef {import('./formatted-words.js').Mark} Mark */
/** @typedef {import('./formatted-words.js').Found} Found */

/**
 * A block of a text. `first` is the number a list begins with, `null` when its items have points;
 * `checked` is `null` for an item without a box.
 * @typedef {{ kind: 'paragraph', spans: readonly Span[] }
 *   | { kind: 'heading', spans: readonly Span[] }
 *   | { kind: 'code', text: string }
 *   | { kind: 'table', text: string }
 *   | { kind: 'list', first: number | null, items: readonly { checked: boolean | null, blocks: readonly Block[] }[] }
 *   | { kind: 'quote', blocks: readonly Block[] }} Block
 */

/** A line, or what is left of it, and its place in the text. @typedef {{ text: string, at: number }} Line */

/** The start of a list item. @typedef {{ indent: number, width: number, number: number | null, checked: boolean | null, rest: Line }} Item */

/**
 * A quote or a list that is open. `within` gives what a line holds inside it, `null` when the line is
 * outside; `another` begins its next item with the line, when it is one.
 * @typedef {object} Holder
 * @property {() => Block[]} blocks
 * @property {(line: Line, inCode: boolean) => Line | null} within
 * @property {(line: Line) => Line | null} another
 * @property {() => void} leave
 */

/**
 * The block that lines are being added to. The `indent` of code is the one of its fence, `null` when
 * the fence stands in the half of the text before this one.
 * @typedef {{ kind: 'paragraph', lines: Line[] }
 *   | { kind: 'table', lines: Line[] }
 *   | { kind: 'code', lines: Line[], mark: string, indent: number | null }} Leaf
 */

/** How deep quotes, lists and marks lie in one another, all together. Deeper ones are shown as typed. */
const DEEPEST = 4;

const QUOTE = /^ {0,3}> ?/;
const ITEM = /^([ \t]*)(?:[-*+]|(\d{1,9})[.)])[ \t]+/;
/** A line that divides a text. Its signs are those of list items, but it begins none. */
const DIVIDER = /^[ \t]*([-*+])(?:[ \t]+\1){2,}[ \t]*$/;
const BOX = /^\[([ xX])\](?:[ \t]+|$)/;
const HEADING = /^ {0,3}#{1,6}[ \t]+(?=\S)/;
const FENCE = /^[ \t]*(`{3,}|~{3,})([^]*)$/;
const FENCE_END = /^[ \t]*(`{3,}|~{3,})[ \t]*$/;
/** The end of a fence that began before this text, where the quote it stands in is not known. */
const CUT_FENCE_END = /^[ \t>]*(`{3,}|~{3,})[ \t]*$/;
/** The name of a language. More than a name is shown: an agent reads it too. */
const LANGUAGE = /^\S{0,30}$/;

/** @param {Line} line @param {number} count @returns {Line} */
const after = ({ text, at }, count) => ({ text: text.slice(count), at: at + count });

/** @param {number} column @param {string} character */
const nextColumn = (column, character) => (character === '\t' ? column + 4 - (column % 4) : column + 1);

/** @param {string} text */
const columnsOf = (text) => Array.from(text).reduce(nextColumn, 0);

/** @param {string} text */
const indentOf = (text) => columnsOf(/^[ \t]*/.exec(text)?.[0] ?? '');

/** A line without so many columns of its indent. @param {Line} line @param {number} columns @returns {Line} */
function unindented(line, columns) {
  let count = 0;
  for (let column = 0; column < columns && /[ \t]/.test(line.text.charAt(count)); count += 1) {
    column = nextColumn(column, line.text.charAt(count));
  }
  return after(line, count);
}

/** What a line of a quote says. @param {Line} line @returns {Line | null} */
const unquoted = (line) => {
  const sign = QUOTE.exec(line.text);
  return sign === null ? null : after(line, sign[0].length);
};

/** @param {Line} line @returns {Item | null} */
function itemOf(line) {
  const sign = ITEM.exec(line.text);
  if (sign === null || DIVIDER.test(line.text)) {
    return null;
  }
  const [all, before = '', number] = sign;
  const said = after(line, all.length);
  const box = BOX.exec(said.text);
  return {
    indent: columnsOf(before),
    width: columnsOf(all),
    number: number === undefined ? null : Number(number),
    checked: box === null ? null : box[1] !== ' ',
    rest: box === null ? said : after(said, box[0].length),
  };
}

/** Begins a quote in the blocks around it. @param {Block[]} around @returns {Holder} */
function quoteIn(around) {
  /** @type {Block[]} */
  const blocks = [];
  around.push({ kind: 'quote', blocks });
  return {
    blocks: () => blocks,
    within: unquoted,
    another: () => null,
    leave: () => {
      if (blocks.length === 0) {
        around.pop();
      }
    },
  };
}

/** Begins a list in the blocks around it, with its first item. @param {Block[]} around @param {Item} first @returns {Holder} */
function listIn(around, first) {
  /** @type {{ checked: boolean | null, blocks: Block[] }[]} */
  const items = [];
  let { indent, width } = first;
  /** @type {Block[]} */
  let blocks = [];
  /** @param {Item} item */
  const add = (item) => {
    blocks = [];
    items.push({ checked: item.checked, blocks });
    ({ indent, width } = item);
  };
  around.push({ kind: 'list', first: first.number, items });
  add(first);
  return {
    blocks: () => blocks,
    within: (line, inCode) => {
      if (inCode || line.text.trim() === '') {
        return unindented(line, width);
      }
      const own = indentOf(line.text);
      if (own <= indent) {
        return null;
      }
      width = Math.min(width, own);
      return unindented(line, width);
    },
    another: (line) => {
      const item = itemOf(line);
      if (item === null || (item.number === null) !== (first.number === null)) {
        return null;
      }
      add(item);
      return item.rest;
    },
    leave: () => {},
  };
}

/**
 * The quote or the list a line begins, and what it says there.
 * @param {Line} line
 * @returns {{ open: (around: Block[]) => Holder, rest: Line } | null}
 */
function begunBy(line) {
  const quoted = unquoted(line);
  if (quoted !== null) {
    return { open: quoteIn, rest: quoted };
  }
  const item = itemOf(line);
  return item === null ? null : { open: (around) => listIn(around, item), rest: item.rest };
}

/** The code whose fence a line is. @param {Line} line @returns {Extract<Leaf, { kind: 'code' }> | null} */
function codeFrom(line) {
  const [, mark = '', said = ''] = FENCE.exec(line.text) ?? [];
  if (mark === '' || (mark.startsWith('`') && said.includes('`'))) {
    return null;
  }
  const name = said.trim();
  return { kind: 'code', mark, indent: indentOf(line.text), lines: LANGUAGE.test(name) ? [] : [{ text: name, at: line.at }] };
}

/** @param {Extract<Leaf, { kind: 'code' }>} code @param {string} line */
function isEndOf({ mark, indent }, line) {
  const sign = (indent === null ? CUT_FENCE_END : FENCE_END).exec(line)?.[1] ?? '';
  return sign.startsWith(mark) && (indent === null || indentOf(line) <= indent + 3);
}

/** The line under the names of a table's columns. @param {string} line */
const isRule = (line) => line.includes('-') && line.includes('|') && !/[^\s|:-]/.test(line);

/** @param {readonly Line[]} lines */
const typed = (lines) => lines.map(({ text }) => text).join('\n');

/**
 * Reads lines into blocks, one line after another.
 * @param {readonly Found[]} found what the server linked, in its order
 * @param {string | null} fence
 */
function reader(found, fence) {
  /** @type {Block[]} */
  const blocks = [];
  /** What is open, the outermost first. @type {Holder[]} */
  const holders = [];
  /** @type {{ leaf: Leaf | null }} */
  const now = { leaf: fence === null ? null : { kind: 'code', mark: fence, indent: null, lines: [] } };
  let next = 0;

  const around = () => holders.at(-1)?.blocks() ?? blocks;

  /** @param {readonly Line[]} lines */
  const said = (lines) => {
    /** @type {Found[]} */
    const here = [];
    let start = 0;
    for (const { text, at } of lines) {
      const end = at + text.length;
      while ((found[next]?.to ?? Infinity) <= at) {
        next += 1;
      }
      for (let place = next, one = found[place]; one !== undefined && one.from < end; place += 1, one = found[place]) {
        here.push({ ...one, from: start + Math.max(one.from, at) - at, to: start + Math.min(one.to, end) - at });
      }
      start += text.length + 1;
    }
    return spansIn(typed(lines), here, DEEPEST - holders.length);
  };

  const endLeaf = () => {
    const { leaf } = now;
    now.leaf = null;
    if (leaf?.kind === 'paragraph') {
      around().push({ kind: 'paragraph', spans: said(leaf.lines) });
    } else if (leaf !== null && (leaf.lines.length > 0 || (leaf.kind === 'code' && leaf.indent !== null))) {
      around().push({ kind: leaf.kind, text: typed(leaf.lines) });
    }
  };

  /** @param {number} count */
  const leaveTo = (count) => {
    endLeaf();
    while (holders.length > count) {
      holders.pop()?.leave();
    }
  };

  /** What a line says in the quotes and lists that go on with it. @param {Line} line */
  const inside = (line) => {
    const inCode = now.leaf?.kind === 'code';
    let rest = line;
    for (const [depth, holder] of holders.entries()) {
      const inner = holder.within(rest, inCode);
      if (inner === null) {
        leaveTo(depth + 1);
        const item = holder.another(rest);
        if (item === null) {
          leaveTo(depth);
        }
        return item ?? rest;
      }
      rest = inner;
    }
    return rest;
  };

  /** Whether the open code or table takes a line. @param {Line} line */
  const goesOn = (line) => {
    const { leaf } = now;
    if (leaf?.kind === 'code') {
      if (isEndOf(leaf, line.text)) {
        endLeaf();
      } else {
        leaf.lines.push(unindented(line, leaf.indent ?? 0));
      }
      return true;
    }
    if (leaf?.kind === 'paragraph' && isRule(line.text) && leaf.lines.at(-1)?.text.includes('|')) {
      const names = leaf.lines.splice(-1);
      if (leaf.lines.length === 0) {
        now.leaf = null;
      }
      endLeaf();
      now.leaf = { kind: 'table', lines: [...names, line] };
      return true;
    }
    if (leaf?.kind === 'table' && line.text.includes('|')) {
      leaf.lines.push(line);
      return true;
    }
    return false;
  };

  /** @param {Line} line */
  const begin = (line) => {
    const code = codeFrom(line);
    const heading = HEADING.exec(line.text);
    if (now.leaf?.kind === 'paragraph' && code === null && heading === null) {
      now.leaf.lines.push(line);
      return;
    }
    endLeaf();
    if (heading !== null) {
      around().push({ kind: 'heading', spans: said([after(line, heading[0].length)]) });
      return;
    }
    now.leaf = code ?? { kind: 'paragraph', lines: [line] };
  };

  return {
    /** @param {Line} line */
    read: (line) => {
      let rest = inside(line);
      if (goesOn(rest)) {
        return;
      }
      while (holders.length < DEEPEST) {
        const inner = begunBy(rest);
        if (inner === null) {
          break;
        }
        endLeaf();
        holders.push(inner.open(around()));
        rest = inner.rest;
      }
      if (rest.text.trim() === '') {
        endLeaf();
      } else {
        begin(rest);
      }
    },
    end: () => {
      const open = now.leaf?.kind === 'code' ? now.leaf.mark : null;
      leaveTo(0);
      return { blocks, fence: open };
    },
  };
}

/** @param {LinkedText} pieces */
function joined(pieces) {
  let text = '';
  /** @type {Found[]} */
  const found = [];
  for (const { text: typedText, link } of pieces) {
    const words = typedText.replaceAll('\r\n', '\n');
    if (link !== null && words !== '') {
      found.push({ from: text.length, to: text.length + words.length, words, link });
    }
    text += words;
  }
  return { text, found };
}

/**
 * A typed text as blocks. A text that was cut in two is read half by half: `fence` is the one that
 * the half before left open, and the answer names the one that this half leaves open.
 * @param {LinkedText} pieces
 * @param {string | null} [fence]
 * @returns {{ blocks: readonly Block[], fence: string | null }}
 */
export function formatted(pieces, fence = null) {
  const { text, found } = joined(pieces);
  if (fence === null && text.includes('>') && !/[^\s>]/.test(text)) {
    return { blocks: [{ kind: 'paragraph', spans: [{ kind: 'text', text }] }], fence };
  }
  const { read, end } = reader(found, fence);
  let at = 0;
  if (text !== '') {
    for (const line of (text.endsWith('\n') ? text.slice(0, -1) : text).split('\n')) {
      read({ text: line, at });
      at += line.length + 1;
    }
  }
  return end();
}
