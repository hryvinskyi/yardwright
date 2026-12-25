// @ts-check
/**
 * How the office is painted: its colours, taken from those of the page, and pictures made of small
 * rectangles. A picture is a list of them, each with its place from the picture's corner, its size
 * and the name of its ink, so the same one is drawn in the light and in the dark.
 */

/** A colour as `#rrggbb`. @typedef {`#${string}`} Hex */

/**
 * A rectangle of a picture: how far right and down, its width and height, and its ink.
 * @template {string} I
 * @typedef {readonly [number, number, number, number, I]} Patch
 */

/** The parts of the page's colours the office takes. @typedef {(name: string) => string} Token */

/** What a picture is painted on. @typedef {Pick<CanvasRenderingContext2D, 'fillStyle' | 'fillRect'>} Canvas */

const WHITE = '#ffffff';

/** Nearly black, with some of the page's violet in it. */
export const NIGHT = '#0b0a18';

/** @param {string} colour @returns {readonly number[]} */
function partsOf(colour) {
  const digits = colour.trim().replace('#', '');
  const full = digits.length === 3 ? Array.from(digits, (digit) => digit + digit).join('') : digits;
  return [0, 2, 4].map((from) => Number.parseInt(full.slice(from, from + 2), 16));
}

/**
 * One colour with some of another in it.
 * @param {string} colour
 * @param {string} other
 * @param {number} share how much of the other, 0 to 1
 * @returns {string}
 */
export function mix(colour, other, share) {
  const into = partsOf(other);
  const mixed = partsOf(colour).map((part, at) => Math.round(part + ((into[at] ?? part) - part) * share));
  return `#${mixed.map((part) => part.toString(16).padStart(2, '0')).join('')}`;
}

/** The colours of things, which the page has none for. */
const LIGHT = Object.freeze({
  floor: '#e9e5f0', seam: '#ded9e8', wall: '#cfc8e2', trim: '#b9b0d4', skirt: '#00000014', sky: '#bfe0f5', haze: '#e4f3fb',
  wood: '#b98352', top: '#d6a571', edge: '#8c5f38', metal: '#a7a3bd', steel: '#7d7995', off: '#1d1c30', paper: '#ffffff', ink: '#b5b1c8',
  leaf: '#4f9d5d', shadow: '#377a45', pot: '#c27a5a', cushion: '#8d7fd6', sofa: '#7265bd', shade: 'rgb(40 30 80 / .16)', board: '#f7f4fc',
  rack: '#4d4a68', shelf: '#625f80', moon: '#ffffff', glow: 'transparent',
  working: '#dfdaec', checks: '#d6e6e1', review: '#ddd3f5', needs_you: '#f4e4c4', resting: '#e5d9e6',
});

/** @type {Readonly<Record<keyof typeof LIGHT, string>>} */
const DARK = Object.freeze({
  floor: '#1d1b2b', seam: '#262338', wall: '#2c2844', trim: '#3b3659', skirt: '#17152240', sky: '#0e1330', haze: '#1b2350',
  wood: '#6d4a31', top: '#8a6243', edge: '#46301f', metal: '#565370', steel: '#3a3850', off: '#11131f', paper: '#cfccdf', ink: '#6d6a86',
  leaf: '#3f8a58', shadow: '#2d6a42', pot: '#8a5a48', cushion: '#4b4480', sofa: '#3a3466', shade: 'rgb(0 0 0 / .35)', board: '#34304d',
  rack: '#23223a', shelf: '#312f4c', moon: '#f3ecc8', glow: 'rgb(167 139 250 / .10)',
  working: '#232136', checks: '#1c2a2b', review: '#282243', needs_you: '#33291a', resting: '#242033',
});

/** The colours of what shines by itself, the same in the light and in the dark. */
const LAMPS = Object.freeze({
  lit: '#1f2036', ok: '#6fe39a', idle: '#3f6b52', wait: '#f5c451', waited: '#5c4c22', alarm: '#f87b70',
  blue: '#8fa3d9', sand: '#d9c08f', mint: '#9ad9b0', face: '#17162a', eye: '#f4f2ff', lid: '#8f8ab0', white: WHITE,
  hair: '#4a3328', tress: '#6d4c3a', skin: '#d9a98a', marker: 'rgb(106 61 224 / .28)',
});

/** @typedef {keyof typeof LIGHT | keyof typeof LAMPS | 'topLit' | 'potLit' | 'trimLit' | 'hem'} Thing the inks of things */

/**
 * The colours of the office.
 * @typedef {object} Paints
 * @property {boolean} dark
 * @property {Readonly<Record<Thing, string>>} inks
 * @property {readonly string[]} crew what the agents wear, by their colour from 1
 * @property {string} on what says that all is well
 * @property {string} warn
 * @property {string} bad
 * @property {string} accent
 */

/**
 * The colours of the office on a page with these.
 * @param {Token} token
 * @returns {Paints}
 */
export function paintsOf(token) {
  const [red = 0] = partsOf(token('--bg'));
  const dark = red < 128;
  const things = dark ? DARK : LIGHT;
  return {
    dark,
    inks: {
      ...things,
      ...LAMPS,
      topLit: mix(things.top, WHITE, 0.25),
      potLit: mix(things.pot, WHITE, 0.3),
      trimLit: mix(things.trim, WHITE, 0.2),
      hem: dark ? 'rgb(255 255 255 / .1)' : 'rgb(42 32 80 / .1)',
    },
    crew: [1, 2, 3, 4, 5, 6].map((colour) => token(`--p${colour}`).trim()),
    on: token('--ok').trim(),
    warn: token('--warn').trim(),
    bad: token('--danger').trim(),
    accent: token('--accent').trim(),
  };
}

/**
 * Paints a picture.
 * @template {string} I
 * @param {Canvas} canvas
 * @param {number} x
 * @param {number} y
 * @param {readonly Patch<I>[]} picture
 * @param {Readonly<Record<I, string>>} inks
 * @returns {void}
 */
export function paint(canvas, x, y, picture, inks) {
  const [left, top] = [Math.round(x), Math.round(y)];
  for (const [right, down, width, height, ink] of picture) {
    canvas.fillStyle = inks[ink];
    canvas.fillRect(left + right, top + down, width, height);
  }
}
