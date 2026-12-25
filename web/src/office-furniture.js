// @ts-check
/**
 * The pictures of what stands in the office and hangs on its wall, and what moves on them: the lines
 * on a screen, the lamps of the racks, the steam of the coffee. Each gives its rectangles for a
 * moment; nothing here paints.
 */

/** @typedef {import('./office-pixels.js').Thing} Ink */
/** @typedef {import('./office-pixels.js').Patch<Ink>} Patch */

/** @type {readonly Patch[]} */
const DESK = [
  [1, 16, 46, 2, 'shade'], [0, 3, 48, 9, 'top'], [0, 3, 48, 1, 'topLit'], [0, 12, 48, 4, 'wood'], [0, 15, 48, 1, 'edge'],
  [2, 16, 2, 2, 'edge'], [44, 16, 2, 2, 'edge'],
  [22, 2, 4, 3, 'steel'], [18, 5, 12, 1, 'steel'], [12, -12, 24, 15, 'steel'], [13, -11, 22, 13, 'off'],
  [16, 8, 16, 3, 'metal'], [17, 9, 14, 1, 'steel'],
  [38, 5, 7, 5, 'paper'], [39, 6, 5, 1, 'ink'], [39, 8, 3, 1, 'ink'],
];

/** How long one line on a screen is written, in milliseconds. */
const LINE_MS = 900;

/** The inks of the lines on a screen. @type {readonly Ink[]} */
const LINE_INKS = ['mint', 'blue', 'sand', 'blue'];

/** A number from 0 to 1 that looks like chance and is always the same. @param {number} of */
const chance = (of) => Math.abs(Math.sin(of * 12.9898) * 43758.5453) % 1;

/**
 * The lines on a screen; the last one grows while somebody types.
 * @param {number} at the moment, in milliseconds
 * @param {number} seed
 * @returns {readonly Patch[]}
 */
function linesAt(at, seed) {
  const [width, rows] = [18, 5];
  const first = Math.floor(at / LINE_MS) - (rows - 1);
  return Array.from({ length: rows }, (_, row) => {
    const roll = chance(first + row + seed);
    const indent = Math.floor(roll * 4) * 2;
    const full = Math.max(3, Math.floor((width - indent) * (0.35 + ((roll * 7) % 1) * 0.6)));
    const written = row === rows - 1 ? Math.floor(full * ((at % LINE_MS) / LINE_MS)) : full;
    return /** @type {Patch} */ ([15 + indent, -9 + row * 2, written, 1, LINE_INKS[Math.floor(roll * 17) % LINE_INKS.length] ?? 'blue']);
  });
}

/**
 * A desk with its screen: dark, or written on by the one who sits there.
 * @param {{ at: number, seed: number } | null} by
 * @returns {readonly Patch[]}
 */
export const desk = (by) => (by === null
  ? [...DESK, [31, 1, 1, 1, 'metal']]
  : [...DESK, [13, -11, 22, 13, 'lit'], ...linesAt(by.at, by.seed), [6, -4, 36, 20, 'glow']]);

/** @type {readonly Patch[]} */
export const CHAIR = [[1, 0, 10, 7, 'steel'], [2, 1, 8, 1, 'metal'], [5, 7, 2, 2, 'steel'], [2, 9, 8, 1, 'steel']];

/**
 * A rack; its lamps blink while checks run.
 * @param {number} at
 * @param {boolean} busy
 * @param {number} turn sets it apart from the ones beside it
 * @returns {readonly Patch[]}
 */
export const rack = (at, busy, turn) => [
  [1, 14, 14, 2, 'shade'], [0, -16, 16, 31, 'steel'], [1, -15, 14, 29, 'rack'],
  ...[0, 1, 2, 3, 4, 5].flatMap((shelf) => /** @type {Patch[]} */ ([
    [2, -13 + shelf * 4, 12, 3, 'shelf'],
    ...[0, 1, 2].map((lamp) => /** @type {Patch} */ ([
      3 + lamp * 2, -12 + shelf * 4, 1, 1, busy && Math.sin(at / (170 + lamp * 60) + shelf * 2.1 + lamp * 1.7 + turn) > 0 ? 'ok' : 'idle',
    ])),
    [10, -12 + shelf * 4, 3, 1, 'steel'],
  ])),
];

/** The most runs and checks the screen by the racks has room for. */
const RESULT_ROWS = 3;
const RESULT_MARKS = 5;

/**
 * The screen by the racks: a row of marks for each run whose checks are on.
 * @param {number} at
 * @param {readonly number[]} runs how many checks each has
 * @returns {readonly Patch[]}
 */
export const results = (at, runs) => [
  [14, 0, 4, 14, 'steel'], [9, 13, 14, 2, 'steel'], [0, -18, 32, 20, 'steel'], [1, -17, 30, 18, 'off'],
  ...runs.slice(0, RESULT_ROWS).flatMap((checks, row) => Array.from({ length: Math.min(checks, RESULT_MARKS) }, (_, mark) => (
    /** @type {Patch} */ ([3 + mark * 5, -15 + row * 5, 4, 3, Math.floor(at / 350 + mark) % 2 === 0 ? 'wait' : 'waited'])
  ))),
];

/** The papers on the table, each with the ink of its lines. @type {readonly { x: number, y: number, lines: readonly Ink[] }[]} */
const PAPERS = [
  { x: 8, y: 7, lines: ['ink', 'mint', 'alarm', 'ink'] },
  { x: 25, y: 10, lines: ['ink', 'mint', 'ink', 'mint'] },
  { x: 44, y: 6, lines: ['alarm', 'ink', 'mint', 'ink'] },
];

/**
 * The table of the review; the papers read now have a marker on them.
 * @param {number} at
 * @param {number} read how many are read
 * @returns {readonly Patch[]}
 */
export const table = (at, read) => [
  [2, 32, 60, 2, 'shade'], [0, 2, 64, 24, 'top'], [0, 2, 64, 1, 'topLit'], [0, 26, 64, 5, 'wood'], [0, 30, 64, 1, 'edge'],
  [3, 31, 2, 3, 'edge'], [59, 31, 2, 3, 'edge'],
  ...PAPERS.flatMap(({ x, y, lines }, sheet) => /** @type {Patch[]} */ ([
    [x, y, 12, 12, 'paper'],
    ...lines.map((ink, line) => /** @type {Patch} */ ([x + 2, y + 2 + line * 2, 5 + ((line * 3 + sheet) % 4), 1, ink])),
    ...(sheet < read ? [/** @type {Patch} */ ([x + 1, y + 1 + (Math.floor(at / 700) % 5) * 2, 10, 2, 'marker'])] : []),
  ])),
];

/** @type {readonly Patch[]} */
export const SOFA = [
  [1, 15, 46, 2, 'shade'], [0, -6, 48, 12, 'sofa'], [1, -5, 46, 1, 'cushion'], [0, 0, 5, 15, 'cushion'], [43, 0, 5, 15, 'cushion'],
  [5, 4, 19, 9, 'cushion'], [25, 4, 18, 9, 'cushion'], [5, 13, 38, 2, 'sofa'],
];

/** The coffee machine, with its steam. @param {number} at @returns {readonly Patch[]} */
export const coffee = (at) => [
  [1, 15, 30, 2, 'shade'], [0, 0, 32, 5, 'top'], [0, 5, 32, 10, 'wood'], [0, 14, 32, 1, 'edge'], [15, 6, 1, 8, 'edge'],
  [4, -13, 12, 14, 'steel'], [5, -12, 10, 3, 'metal'], [6, -7, 8, 7, 'off'], [8, -3, 4, 3, 'paper'], [13, -11, 1, 1, 'alarm'],
  [21, -3, 3, 4, 'pot'], [26, -3, 3, 4, 'blue'],
  ...[0, 1, 2].map((puff) => {
    const up = Math.floor(at / 260 + puff * 4) % 12;
    return /** @type {Patch} */ ([9 + ((puff + Math.floor(up / 3)) % 2), -5 - up, 1, 1, up < 8 ? 'paper' : 'ink']);
  }),
];

/** @type {readonly Patch[]} */
export const PLANT = [
  [3, 14, 10, 2, 'shade'], [4, 7, 8, 8, 'pot'], [4, 7, 8, 1, 'potLit'], [6, -6, 4, 13, 'leaf'], [2, -3, 4, 8, 'shadow'],
  [10, -4, 4, 9, 'shadow'], [4, -9, 3, 7, 'shadow'], [9, -10, 3, 8, 'leaf'], [0, 0, 3, 3, 'leaf'], [13, 1, 3, 3, 'leaf'],
];

/** The person whose page it is, seen from behind at their own desk. @param {number} at @returns {readonly import('./office-pixels.js').Patch<Ink | 'shirt' | 'shirtDim'>[]} */
export function viewer(at) {
  const beat = Math.floor(at / 400) % 9;
  return [
    [2, 18, 10, 2, 'shade'], [3, 9, 8, 8, 'shirtDim'], [3, 9, 8, 1, 'shirt'],
    [1, beat === 1 ? 9 : 10, 2, 4, 'shirt'], [11, beat === 2 ? 9 : 10, 2, 4, 'shirt'],
    [3, 1, 8, 8, 'hair'], [2, 2, 10, 5, 'hair'], [4, 1, 5, 1, 'tress'], [5, 8, 4, 2, 'skin'],
  ];
}

/** A window, with the sky of the day or of the night. @param {boolean} dark @returns {readonly Patch[]} */
export const pane = (dark) => [
  [0, 0, 34, 20, 'trim'], [1, 1, 32, 18, 'sky'], [1, 11, 32, 8, 'haze'],
  .../** @type {readonly Patch[]} */ (dark
    ? [[24, 4, 4, 4, 'moon'], [23, 3, 3, 3, 'sky'], [5, 4, 1, 1, 'moon'], [11, 8, 1, 1, 'moon'], [17, 3, 1, 1, 'moon'], [29, 11, 1, 1, 'moon'], [8, 13, 1, 1, 'moon']]
    : [[5, 5, 9, 2, 'moon'], [7, 4, 5, 1, 'moon'], [20, 9, 8, 2, 'moon']]),
  [16, 1, 2, 18, 'trim'], [-1, 19, 36, 2, 'trimLit'],
];

/** The inks of the cards on the wall. @type {readonly Ink[]} */
const CARD_INKS = ['blue', 'mint', 'alarm', 'sand', 'cushion'];

/** The project's board on the wall, with its cards. @param {readonly number[]} columns how many each column has @returns {readonly Patch[]} */
export const wallBoard = (columns) => [
  [0, 0, 46, 21, 'wood'], [1, 1, 44, 19, 'board'],
  ...columns.slice(0, 5).flatMap((cards, column) => Array.from({ length: Math.min(cards, 4) }, (_, card) => (
    /** @type {Patch} */ ([3 + column * 9, 3 + card * 4, 6, 3, CARD_INKS[(column + card) % CARD_INKS.length] ?? 'blue'])
  ))),
];

/** @type {readonly Patch[]} */
export const CLOCK = [[1, 0, 9, 11, 'steel'], [0, 1, 11, 9, 'steel'], [1, 1, 9, 9, 'paper'], [5, 5, 1, 3, 'face'], [5, 5, 3, 1, 'face']];
