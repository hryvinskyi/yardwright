// @ts-check
/**
 * Draws the office as it is at a moment: the floor and the wall, then all that stands on the floor
 * from the back to the front, so that whoever is nearer covers what is behind.
 */

import {
  CHAIR, CLOCK, PLANT, SOFA, coffee, desk, pane, rack, results, table, viewer, wallBoard,
} from './office-furniture.js';
import { AGENT_CORNER, HELPER_CORNER, SIGN_CORNER, STANDS, agent, helper, signOver, suitOf } from './office-figures.js';
import { NIGHT, mix, paint } from './office-pixels.js';
import { TILE, WALL_ROWS } from './office-plan.js';
import { lookOf, signOf } from './office-poses.js';

/** @typedef {import('./office-pixels.js').Paints} Paints */
/** @typedef {import('./office-plan.js').Plan} Plan */
/** @typedef {import('./office-plan.js').Thing} Thing */

/**
 * Somebody at work as the office draws them.
 * @typedef {import('./office-poses.js').Worker & { colour: number, helpers: number, checks: number | null }} Drawn
 */

/** @typedef {import('./office-walk.js').Figure<Drawn>} Figure */

/**
 * What the office shows besides those in it.
 * @typedef {object} Scene
 * @property {readonly number[]} board how many cards the columns of the project's board have
 * @property {number} viewer the colour of the person who looks at the page
 * @property {string | null} pointed whom the page points at
 */

/** Where the helpers of one at a desk stand, from the desk's middle. */
const BESIDE = Object.freeze([[-17, -1], [17, -1], [-26, 1], [26, 1]]);

/** How many checks one that waits for the first result of them is shown with. */
const SOME_CHECKS = 3;

const FLOORBOARD = 12;

/** @typedef {{ canvas: import('./office-pixels.js').Canvas, plan: Plan, figures: readonly Figure[], scene: Scene, paints: Paints, at: number }} Drawing */

/** @param {Paints} paints @param {number} colour */
const wornOf = ({ crew, accent }, colour) => crew[colour - 1] ?? accent;

/** @param {Drawing} drawing */
function drawRoom({ canvas, plan: { width, height, rooms, door }, scene, paints: { dark, inks } }) {
  /** @param {string} colour @param {number} x @param {number} y @param {number} wide @param {number} tall */
  const fill = (colour, x, y, wide, tall) => {
    canvas.fillStyle = colour;
    canvas.fillRect(x, y, wide, tall);
  };
  const wall = WALL_ROWS * TILE;
  fill(inks.floor, 0, 0, width, height);
  for (let y = wall, board = 0; y < height; y += FLOORBOARD, board += 1) {
    fill(inks.seam, 0, y, width, 1);
    for (let x = (board * 53) % 97; x < width; x += 97) {
      fill(inks.seam, x, y, 1, FLOORBOARD);
    }
  }
  fill(mix(inks.wall, NIGHT, 0.35), door.x - 14, height - 6, 28, 6);
  fill(mix(inks.wall, NIGHT, 0.15), door.x - 11, height - 4, 22, 4);
  for (const place of /** @type {(keyof typeof rooms)[]} */ (Object.keys(rooms))) {
    const box = rooms[place];
    const [x, y] = [box.x * TILE - 4, box.y * TILE + (box.y === WALL_ROWS ? 1 : -1)];
    const [wide, tall] = [box.width * TILE + 8, box.height * TILE + 2];
    fill(inks[place], x, y, wide, tall);
    fill(inks.hem, x + 2, y + 2, wide - 4, 1);
    fill(inks.hem, x + 2, y + tall - 3, wide - 4, 1);
    fill(inks.hem, x + 2, y + 3, 1, tall - 6);
    fill(inks.hem, x + wide - 3, y + 3, 1, tall - 6);
  }
  fill(inks.wall, 0, 0, width, wall - 2);
  fill(inks.trim, 0, 0, width, 2);
  fill(inks.trim, 0, wall - 5, width, 3);
  fill(inks.skirt, 0, wall - 2, width, 3);
  paint(canvas, 18, 5, pane(dark), inks);
  paint(canvas, 66, 5, wallBoard(scene.board), inks);
  paint(canvas, 126, 5, pane(dark), inks);
  paint(canvas, 174, 8, CLOCK, inks);
  if (width > 240) {
    paint(canvas, 198, 5, pane(dark), inks);
  }
}

/**
 * How each piece of furniture is painted; `by` is who is at its spot.
 * @type {Readonly<Record<import('./office-plan.js').Kind, (thing: Thing, by: Figure | null, drawing: Drawing) => void>>}
 */
const FURNITURE = {
  desk: ({ x, y, spot }, by, { canvas, paints: { inks }, at }) => {
    const theirs = spot === 'viewer' ? { at: at / 3, seed: 3 } : null;
    paint(canvas, x, y, desk(by === null ? theirs : { at: at + by.seed * 700, seed: by.seed }), inks);
  },
  chair: ({ x, y }, by, { canvas, paints: { inks } }) => {
    if (by === null) {
      paint(canvas, x - 6, y - 8, CHAIR, inks);
    }
  },
  rack: ({ x, y, turn }, _, { canvas, figures, paints: { inks }, at }) => {
    paint(canvas, x, y, rack(at, checksOf(figures).length > 0, turn), inks);
  },
  results: ({ x, y }, _, { canvas, figures, paints: { inks }, at }) => {
    paint(canvas, x, y, results(at, checksOf(figures)), inks);
  },
  table: ({ x, y }, _, { canvas, figures, paints: { inks }, at }) => {
    paint(canvas, x, y, table(at, figures.filter(({ way, guest: { reviews } }) => reviews !== null && way.length === 0).length), inks);
  },
  viewer: ({ x, y }, _, { canvas, scene, paints, at }) => {
    const shirt = wornOf(paints, scene.viewer);
    paint(canvas, x - 7, y - 19, viewer(at), { ...paints.inks, shirt, shirtDim: mix(shirt, NIGHT, 0.2) });
    paint(canvas, x - 6, y - 8, CHAIR, paints.inks);
  },
  sofa: ({ x, y }, _, { canvas, paints: { inks } }) => paint(canvas, x, y, SOFA, inks),
  coffee: ({ x, y }, _, { canvas, paints: { inks }, at }) => paint(canvas, x, y, coffee(at), inks),
  plant: ({ x, y }, _, { canvas, paints: { inks } }) => paint(canvas, x, y, PLANT, inks),
};

/** How many checks each of those by the racks waits for. @param {readonly Figure[]} figures @returns {readonly number[]} */
const checksOf = (figures) => figures.flatMap(({ guest: { place, checks }, leaves, way }) => (
  place === 'checks' && !leaves && way.length === 0 ? [checks ?? SOME_CHECKS] : []
));

/** @param {Figure} figure @param {Drawing} drawing */
function drawFigure(figure, { canvas, paints, scene, at }) {
  const { x, y, seed, guest } = figure;
  const look = lookOf(figure, at);
  if (scene.pointed === guest.key) {
    const ring = { accent: paints.accent };
    paint(canvas, x - 9, y - 1, [[2, -1, 14, 1, 'accent'], [0, 0, 18, 2, 'accent'], [2, 2, 14, 1, 'accent']], ring);
  }
  const suit = suitOf(wornOf(paints, guest.colour), look.bulb, paints);
  paint(canvas, x + AGENT_CORNER.x, y + AGENT_CORNER.y, agent(look), { ...paints.inks, ...suit });
  if (look.sits && look.facing === 'back') {
    paint(canvas, x - 6, y - 8, CHAIR, paints.inks);
  }
  if (figure.way.length === 0 && guest.place === 'working') {
    BESIDE.slice(0, guest.helpers).forEach(([right = 0, down = 0], place) => {
      const beat = Math.floor((at + seed * 31 + place * 340) / 420);
      paint(canvas, x + right + HELPER_CORNER.x, y + down + HELPER_CORNER.y, helper(beat), { ...paints.inks, ...suit });
    });
  }
}

/** @param {Figure} figure @param {Drawing} drawing */
function drawSign(figure, { canvas, paints: { dark, inks, warn, bad, accent }, at }) {
  const sign = figure.leaves ? null : signOf(figure);
  if (sign !== null) {
    const grounds = { answer: warn, look: accent, help: bad, sleep: 'transparent' };
    const mark = sign === 'sleep' ? inks.ink : dark ? inks.face : inks.white;
    paint(canvas, figure.x + SIGN_CORNER.x, figure.y + SIGN_CORNER.y, signOver(sign, at), { ground: grounds[sign], mark });
  }
}

/**
 * Draws one moment of the office.
 * @param {Drawing} drawing
 * @returns {void}
 */
export function drawOffice(drawing) {
  const { plan, figures } = drawing;
  drawRoom(drawing);
  const there = new Map(figures.filter(({ way }) => way.length === 0).map((figure) => [figure.spot.id, figure]));
  const standing = [
    ...plan.things.map((thing) => ({
      base: thing.base,
      draw: () => FURNITURE[thing.kind](thing, thing.spot === null ? null : there.get(thing.spot) ?? null, drawing),
    })),
    ...figures.map((figure) => ({ base: figure.y, draw: () => drawFigure(figure, drawing) })),
  ];
  standing.sort((a, b) => a.base - b.base);
  standing.forEach(({ draw }) => draw());
  figures.forEach((figure) => drawSign(figure, drawing));
}

/** The size of a portrait, in the office's pixels. */
export const PORTRAIT = Object.freeze({ width: 18, height: 24 });

/**
 * Draws a still picture of one agent, as it stands in the list.
 * @param {import('./office-pixels.js').Canvas} canvas
 * @param {Pick<Drawn, 'colour' | 'place'>} agentShown
 * @param {Paints} paints
 * @returns {void}
 */
export function drawPortrait(canvas, { colour, place }, paints) {
  /** @type {import('./office-figures.js').Look} */
  const look = { ...STANDS, bulb: place === 'needs_you' ? 'waits' : place === 'resting' ? 'off' : 'on', awake: place !== 'resting' };
  paint(canvas, 9 + AGENT_CORNER.x, 23 + AGENT_CORNER.y, agent(look), { ...paints.inks, ...suitOf(wornOf(paints, colour), look.bulb, paints) });
}
