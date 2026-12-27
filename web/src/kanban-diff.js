// @ts-check
/**
 * The lines of a changed file, from what git says of it, and how they are laid out for reading.
 */

/**
 * A line of a changed file: where it stands before the change and after it, and whether the file ends
 * with it without a line break.
 * @typedef {{ kind: 'kept' | 'added' | 'removed', old: number | null, now: number | null, text: string, cut: boolean }} Line
 */

/** Lines that stand together, and the name git gives to where they are, such as a function's. @typedef {{ name: string, lines: readonly Line[] }} Hunk */

/** Two lines side by side: how it was, and how it is now. @typedef {{ before: Line | null, after: Line | null }} Pair */

/** The head of a hunk. What git names it by can hold any character but the end of the line. */
const HEAD = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@ ?(.*)$/s;

/** How many lines a head counts, which git leaves out when it is one. @param {string | undefined} count */
const counted = (count) => (count === undefined ? 1 : Number(count));

/**
 * The hunks of a file. A line is read by how many lines the head says there are, so that one that looks
 * like a head is a line all the same.
 * @param {string} patch what git says of the file, from its first head on
 * @returns {readonly Hunk[]}
 */
export function hunksOf(patch) {
  /** @type {{ name: string, lines: Line[] }[]} */
  const hunks = [];
  let [old, now, oldLeft, nowLeft] = [0, 0, 0, 0];
  for (const row of patch.split('\n')) {
    const lines = hunks.at(-1)?.lines;
    const [mark, text] = [row.slice(0, 1), row.slice(1)];
    if (mark === '\\') {
      const last = lines?.at(-1);
      if (last !== undefined) {
        last.cut = true;
      }
      continue;
    }
    if (oldLeft === 0 && nowLeft === 0) {
      const head = HEAD.exec(row);
      if (head !== null) {
        [old, oldLeft, now, nowLeft] = [Number(head[1]), counted(head[2]), Number(head[3]), counted(head[4])];
        hunks.push({ name: head[5] ?? '', lines: [] });
      }
      continue;
    }
    if (mark === '+') {
      lines?.push({ kind: 'added', old: null, now, text, cut: false });
    } else if (mark === '-') {
      lines?.push({ kind: 'removed', old, now: null, text, cut: false });
    } else {
      lines?.push({ kind: 'kept', old, now, text, cut: false });
    }
    if (mark !== '+') {
      old += 1;
      oldLeft -= 1;
    }
    if (mark !== '-') {
      now += 1;
      nowLeft -= 1;
    }
  }
  return hunks;
}

/**
 * The line of a file, as it is now, that its first change is at: where lines were only taken away, the one
 * after them, or the one before when none follows.
 * @param {readonly Hunk[]} hunks
 * @returns {number}
 */
export function firstChanged(hunks) {
  const lines = hunks.flatMap(({ lines }) => lines);
  const at = Math.max(0, lines.findIndex(({ kind }) => kind !== 'kept'));
  const isThere = (/** @type {Line} */ { now }) => now !== null;
  return (lines.slice(at).find(isThere) ?? lines.slice(0, at).filter(isThere).at(-1))?.now ?? 1;
}

/**
 * The runs of lines that changed, with the kept lines between them.
 * @param {readonly Line[]} lines
 * @returns {readonly ({ kept: Line } | { removed: readonly Line[], added: readonly Line[] })[]}
 */
function blocksOf(lines) {
  /** @type {({ kept: Line } | { removed: Line[], added: Line[] })[]} */
  const blocks = [];
  for (const line of lines) {
    if (line.kind === 'kept') {
      blocks.push({ kept: line });
      continue;
    }
    let block = blocks.at(-1);
    if (block === undefined || 'kept' in block || (line.kind === 'removed' && block.added.length > 0)) {
      block = { removed: [], added: [] };
      blocks.push(block);
    }
    block[line.kind].push(line);
  }
  return blocks;
}

/** @param {string} text */
const withoutSpaces = (text) => text.replace(/\s+/g, '');

/**
 * Finds lines that say the same but for their spaces, each search going on from the one before.
 * @param {readonly Line[]} lines
 * @returns {(line: Line, from: number) => number} where the first such line stands at `from` or after it;
 *   -1 when there is none. `from` never goes back
 */
function alikeIn(lines) {
  /** @type {Map<string, { places: number[], next: number }>} */
  const known = new Map();
  lines.forEach(({ text }, at) => {
    const words = withoutSpaces(text);
    const same = known.get(words) ?? { places: [], next: 0 };
    same.places.push(at);
    known.set(words, same);
  });
  return ({ text }, from) => {
    const same = known.get(withoutSpaces(text));
    if (same === undefined) {
      return -1;
    }
    while ((same.places[same.next] ?? from) < from) {
      same.next += 1;
    }
    return same.places[same.next] ?? -1;
  };
}

/**
 * The lines with those that differ in nothing but spaces taken as kept, worded as they are now.
 * @param {readonly Line[]} lines
 * @returns {readonly Line[]}
 */
export function besidesSpaces(lines) {
  return blocksOf(lines).flatMap((block) => {
    if ('kept' in block) {
      return [block.kept];
    }
    /** @type {Line[]} */
    const read = [];
    const alike = alikeIn(block.removed);
    let from = 0;
    /** @type {Line[]} */
    let added = [];
    for (const line of block.added) {
      const same = alike(line, from);
      const was = block.removed[same];
      if (was === undefined) {
        added.push(line);
        continue;
      }
      read.push(...block.removed.slice(from, same), ...added, { ...line, kind: 'kept', old: was.old });
      added = [];
      from = same + 1;
    }
    return [...read, ...block.removed.slice(from), ...added];
  });
}

/**
 * The lines side by side: a kept one stands on both sides, and what came in place of removed lines
 * stands beside them.
 * @param {readonly Line[]} lines
 * @returns {readonly Pair[]}
 */
export function pairsOf(lines) {
  return blocksOf(lines).flatMap((block) => ('kept' in block
    ? [{ before: block.kept, after: block.kept }]
    : Array.from({ length: Math.max(block.removed.length, block.added.length) }, (_, at) => ({
      before: block.removed[at] ?? null,
      after: block.added[at] ?? null,
    }))));
}
