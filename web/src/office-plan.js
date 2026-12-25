// @ts-check
/**
 * The plan of the office: its rooms, the furniture, the spots where somebody can be, and the way from
 * one spot to another. A room stands for what the work of an agent needs next. There are two plans, a
 * wide one and a tall one for a narrow page. Everything is measured in the office's own pixels; the
 * floor is laid out in tiles. Pure.
 */

/** @typedef {import('./agents-crew.js').Place} Room */
/** @typedef {{ x: number, y: number }} Point */
/** @typedef {'front' | 'back' | 'left' | 'right'} Facing */

/** What stands in the office. @typedef {'desk' | 'chair' | 'rack' | 'results' | 'table' | 'viewer' | 'sofa' | 'coffee' | 'plant'} Kind */

/**
 * A piece of furniture, from its upper left corner. What stands lower on the picture is drawn over
 * what stands higher: `base` is where its feet are.
 * @typedef {{ kind: Kind, x: number, y: number, base: number, spot: string | null, turn: number }} Thing
 */

/**
 * A place for one agent: the tile a way leads to, and where its feet are.
 * @typedef {object} Spot
 * @property {string} id
 * @property {number} column
 * @property {number} row
 * @property {number} x
 * @property {number} y
 * @property {Facing} facing
 * @property {boolean} sits
 * @property {string | null} reviews the spot whose work is reviewed from here; `null` for a spot to work at
 * @property {boolean} close whether another spot is so near that a long name would cover its name
 * @property {boolean} over whether the name stands over the head, not under the feet
 */

/** @typedef {{ x: number, y: number, width: number, height: number }} Box a room, in tiles */

/**
 * @typedef {object} Plan
 * @property {number} columns
 * @property {number} rows
 * @property {number} width
 * @property {number} height
 * @property {Readonly<Record<Room, Box>>} rooms
 * @property {Readonly<Record<Room, readonly Spot[]>>} spots
 * @property {readonly Thing[]} things
 * @property {ReadonlySet<number>} closed the tiles nobody walks on
 * @property {Spot} door
 * @property {Spot} cup where one at rest goes for a coffee
 * @property {Point} viewer the person who looks at the page, at their own desk
 */

/** The side of a tile. */
export const TILE = 16;

/** How many tiles at the top are the wall. */
export const WALL_ROWS = 2;

/** How far above the lower edge of a tile the feet of one who stands on it are. */
const FEET = 2;

/** @typedef {{ columns: number, rows: number, door: readonly [number, number], rooms: Readonly<Record<Room, Box>>, plants: readonly (readonly [number, number])[] }} Layout */

/** @param {number} x @param {number} y @param {number} width @returns {Box} */
const room = (x, y, width) => ({ x, y, width, height: 7 });

/** @type {Layout} */
const WIDE = {
  columns: 22,
  rows: 18,
  door: [7, 17],
  rooms: { working: room(1, 2, 12), checks: room(15, 2, 6), resting: room(1, 10, 6), review: room(8, 10, 6), needs_you: room(15, 10, 6) },
  plants: [[13, 3], [21, 8]],
};

/** @type {Layout} */
const TALL = {
  columns: 14,
  rows: 26,
  door: [13, 25],
  rooms: { working: room(1, 2, 12), checks: room(1, 10, 6), review: room(7, 10, 6), resting: room(1, 18, 6), needs_you: room(7, 18, 6) },
  plants: [],
};

/**
 * Furnishes a layout.
 * @param {Layout} layout
 * @returns {Plan}
 */
function furnished({ columns, rows, door: [doorColumn, doorRow], rooms, plants }) {
  /** @type {Set<number>} */
  const closed = new Set();
  /** @type {Thing[]} */
  const things = [];
  /** @type {Record<Room, Spot[]>} */
  const spots = { working: [], checks: [], review: [], needs_you: [], resting: [] };

  /** @param {number} column @param {number} row @param {number} [across] @param {number} [down] */
  const close = (column, row, across = 1, down = 1) => {
    for (let x = column; x < column + across; x += 1) {
      for (let y = row; y < row + down; y += 1) {
        closed.add(y * columns + x);
      }
    }
  };

  /** @param {string} id @param {number} column @param {number} row @param {Partial<Spot>} [how] @returns {Spot} */
  const spotAt = (id, column, row, how = {}) => ({
    id,
    column,
    row,
    x: (column + 0.5) * TILE,
    y: (row + 1) * TILE - FEET,
    facing: 'front',
    sits: false,
    reviews: null,
    close: false,
    over: false,
    ...how,
  });

  /** @param {Room} where @param {number} column @param {number} row @param {Partial<Spot>} [how] */
  const spot = (where, column, row, how) => {
    const made = spotAt(`${where}-${spots[where].length}`, column, row, how);
    spots[where].push(made);
    return made.id;
  };

  /** @param {Kind} kind @param {number} column @param {number} row @param {number} depth from its upper edge to its feet @param {Partial<Thing>} [how] */
  const thing = (kind, column, row, depth, how = {}) => {
    things.push({ kind, x: column * TILE, y: row * TILE, base: row * TILE + depth, spot: null, turn: 0, ...how });
  };

  close(0, 0, columns, WALL_ROWS);

  const desks = rooms.working;
  for (const row of [0, 1]) {
    for (const across of [0, 4, 8]) {
      const [column, line] = [desks.x + across, desks.y + 1 + row * 3];
      const id = spot('working', column + 1, line + 1, { facing: 'back', sits: true, y: (line + 1) * TILE + 12 });
      close(column, line, 3);
      close(column + 1, line + 1);
      thing('desk', column, line, 12, { spot: id });
      thing('chair', column + 1, line + 1, 11, { x: (column + 1.5) * TILE, y: (line + 1) * TILE + 12, spot: id });
    }
  }

  const checks = rooms.checks;
  for (const across of [0, 1, 4, 5]) {
    close(checks.x + across, checks.y + 1);
    thing('rack', checks.x + across, checks.y + 1, 14, { turn: across });
  }
  close(checks.x + 2, checks.y + 1, 2);
  thing('results', checks.x + 2, checks.y + 1, 13);
  for (const [across, down] of /** @type {const} */ ([[1, 3], [4, 3], [2, 5], [5, 5], [0, 5]])) {
    spot('checks', checks.x + across, checks.y + down, { facing: 'back', close: true });
  }

  const review = rooms.review;
  close(review.x + 1, review.y + 2, 4, 2);
  thing('table', review.x + 1, review.y + 2, 2 * TILE - 3);
  for (const [across, aside] of /** @type {const} */ ([[1, -6], [3, 4]])) {
    const x = (review.x + across + 1) * TILE + aside;
    const reviewed = spot('review', review.x + across, review.y + 4, { x, facing: 'back', close: true });
    spot('review', review.x + across, review.y + 1, { x, y: (review.y + 2) * TILE + 4, reviews: reviewed, over: true });
  }

  const needs = rooms.needs_you;
  const viewer = { x: (needs.x + 2.5) * TILE, y: (needs.y + 6) * TILE + 12 };
  close(needs.x + 1, needs.y + 5, 3);
  close(needs.x + 2, needs.y + 6);
  thing('desk', needs.x + 1, needs.y + 5, 12, { spot: 'viewer' });
  things.push({ kind: 'viewer', ...viewer, base: viewer.y, spot: 'viewer', turn: 0 });
  for (const [across, down, lower] of /** @type {const} */ ([[0, 2, -4], [2, 2, -4], [4, 2, -4], [5, 5, 5], [0, 5, 5]])) {
    const [column, row] = [needs.x + across, needs.y + down];
    spot('needs_you', column, row, { x: (column + 0.5) * TILE + 4, y: (row + 1) * TILE - FEET + lower, close: true });
  }

  const rest = rooms.resting;
  close(rest.x, rest.y + 1, 3);
  close(rest.x + 4, rest.y, 2);
  close(rest.x + 5, rest.y + 4);
  thing('sofa', rest.x, rest.y + 1, 5);
  thing('coffee', rest.x + 4, rest.y, 14);
  thing('plant', rest.x + 5, rest.y + 4, TILE);
  for (const [across, x] of /** @type {const} */ ([[0, 9], [2, 39]])) {
    spot('resting', rest.x + across, rest.y + 1, { sits: true, x: rest.x * TILE + x, y: (rest.y + 2) * TILE - 1, close: true });
  }
  for (const [across, down] of /** @type {const} */ ([[1, 4], [3, 4], [2, 6], [4, 6], [0, 6]])) {
    spot('resting', rest.x + across, rest.y + down, { close: true });
  }

  for (const [column, row] of plants) {
    close(column, row);
    thing('plant', column, row, TILE);
  }

  return {
    columns,
    rows,
    width: columns * TILE,
    height: rows * TILE,
    rooms,
    spots,
    things,
    closed,
    door: spotAt('door', doorColumn, doorRow, { y: (doorRow + 1) * TILE + 4, facing: 'back' }),
    cup: spotAt('cup', rest.x + 4, rest.y + 1, { facing: 'back' }),
    viewer,
  };
}

/** The narrowest page, in its own pixels, the wide plan can be read on. */
const NARROW = 560;

const PLANS = Object.freeze({ wide: furnished(WIDE), tall: furnished(TALL) });

/** The plan for a page as wide as this. @param {number} width @returns {Plan} */
export const planFor = (width) => (width < NARROW ? PLANS.tall : PLANS.wide);

/** @param {number} value @param {number} from @param {number} to */
const within = (value, from, to) => Math.max(from, Math.min(to, value));

/**
 * The shortest way from a point to a spot over the tiles somebody can walk on, as the points to pass
 * through, the spot itself last. It is empty when no way leads there.
 * @param {Plan} plan
 * @param {Point} from
 * @param {Spot} to
 * @returns {readonly Point[]}
 */
export function wayTo({ columns, rows, closed }, from, to) {
  const start = within(Math.floor((from.y - 1) / TILE), WALL_ROWS, rows - 1) * columns
    + within(Math.floor(from.x / TILE), 0, columns - 1);
  const goal = to.row * columns + to.column;
  /** The tile each tile was reached from. @type {Map<number, number>} */
  const cameFrom = new Map([[start, start]]);
  const reached = [start];
  for (const tile of reached) {
    if (tile === goal) {
      break;
    }
    const column = tile % columns;
    const beside = [
      ...(column + 1 < columns ? [tile + 1] : []),
      ...(column > 0 ? [tile - 1] : []),
      tile + columns,
      tile - columns,
    ];
    for (const next of beside) {
      if (next >= 0 && next < rows * columns && !cameFrom.has(next) && (next === goal || !closed.has(next))) {
        cameFrom.set(next, tile);
        reached.push(next);
      }
    }
  }
  if (!cameFrom.has(goal)) {
    return [];
  }
  /** @type {Point[]} */
  const between = [];
  for (let tile = cameFrom.get(goal) ?? start; tile !== start; tile = cameFrom.get(tile) ?? start) {
    between.unshift({ x: ((tile % columns) + 0.5) * TILE, y: (Math.floor(tile / columns) + 1) * TILE - FEET });
  }
  return [...between, { x: to.x, y: to.y }];
}
