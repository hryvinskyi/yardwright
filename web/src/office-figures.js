// @ts-check
/**
 * The pictures of those who work in the office: an agent in every pose, a helper beside its desk, and
 * the sign over the head of one that waits or rests. A picture is measured from the point between
 * the feet. Nothing here paints.
 */

import { NIGHT, mix } from './office-pixels.js';

/** @typedef {import('./office-pixels.js').Thing} Thing */
/** @typedef {'body' | 'bodyLit' | 'bodyDim' | 'line' | 'bulb'} Suit what an agent wears */
/** @typedef {import('./office-pixels.js').Patch<Thing | Suit>} Patch */

/** What the lamp on the head says: at work, waiting, or at rest. @typedef {'on' | 'dim' | 'waits' | 'off'} Bulb */

/**
 * How an agent looks at a moment.
 * @typedef {object} Look
 * @property {import('./office-plan.js').Facing} facing
 * @property {0 | 1 | -1} stride which foot is ahead
 * @property {boolean} sits
 * @property {'down' | 'type' | 'wave' | 'hold'} arms
 * @property {0 | 1 | 2} beat which hand moves
 * @property {boolean} awake whether the eyes are open
 * @property {readonly [number, number]} gaze where the eyes look, in pixels from the middle
 * @property {0 | 1} breath
 * @property {Bulb} bulb
 */

/** How one stands who does nothing. @type {Readonly<Look>} */
export const STANDS = Object.freeze({
  facing: 'front', stride: 0, sits: false, arms: 'down', beat: 0, awake: true, gaze: /** @type {const} */ ([0, 0]), breath: 0, bulb: 'on',
});

/** The inks of what an agent wears. @param {string} colour @param {Bulb} bulb @param {import('./office-pixels.js').Paints} paints @returns {Readonly<Record<Suit, string>>} */
export function suitOf(colour, bulb, { dark, inks, on, warn }) {
  const body = dark ? mix(colour, NIGHT, 0.1) : mix(colour, '#ffffff', 0.3);
  const lamps = { on, dim: mix(on, NIGHT, 0.35), waits: warn, off: inks.metal };
  return {
    body,
    bodyLit: mix(body, '#ffffff', 0.35),
    bodyDim: mix(body, NIGHT, 0.25),
    line: mix(body, NIGHT, dark ? 0.55 : 0.48),
    bulb: lamps[bulb],
  };
}

/** @param {Look} look @returns {readonly Patch[]} */
function legsOf({ facing, stride, sits }) {
  if (sits) {
    return facing === 'front' ? [[4, 15, 2, 3, 'steel'], [8, 15, 2, 3, 'steel'], [3, 18, 3, 1, 'line'], [8, 18, 3, 1, 'line']] : [];
  }
  if (facing === 'left' || facing === 'right') {
    const toe = facing === 'right' ? 1 : 0;
    return [
      [5 - stride, 15, 2, 4, 'steel'], [7 + stride, 15, 2, 4, 'metal'],
      [4 - stride + toe, 18, 3, 1, 'line'], [6 + stride + toe, 18, 3, 1, 'line'],
    ];
  }
  return [
    [4, 15, 2, stride > 0 ? 3 : 4, 'steel'], [8, 15, 2, stride < 0 ? 3 : 4, 'steel'],
    [3, stride > 0 ? 17 : 18, 3, 1, 'line'], [8, stride < 0 ? 17 : 18, 3, 1, 'line'],
  ];
}

/**
 * How each way of holding the arms is drawn.
 * @type {Readonly<Record<Look['arms'], (look: Look) => readonly Patch[]>>}
 */
const ARMS = {
  type: ({ beat }) => {
    const [left, right] = [beat === 1 ? 1 : 0, beat === 2 ? 1 : 0];
    return [
      [1, 9 - left, 2, 4, 'bodyDim'], [11, 9 - right, 2, 4, 'bodyDim'], [1, 8 - left, 2, 1, 'metal'], [11, 8 - right, 2, 1, 'metal'],
    ];
  },
  wave: ({ beat }) => {
    const up = beat === 1 ? 1 : 0;
    return [
      [1, 10, 2, 4, 'bodyDim'], [1, 14, 2, 1, 'metal'], [11, 6 - up, 2, 5, 'bodyDim'], [11 + up, 4 - up, 2, 2, 'metal'],
    ];
  },
  hold: () => [
    [1, 10, 2, 3, 'bodyDim'], [11, 10, 2, 3, 'bodyDim'], [3, 12, 8, 5, 'paper'], [4, 13, 5, 1, 'ink'], [4, 15, 3, 1, 'ink'],
  ],
  down: ({ facing, stride }) => {
    if (facing === 'left' || facing === 'right') {
      return [[6 + stride, 10, 2, 4, 'bodyDim'], [6 + stride, 14, 2, 1, 'metal']];
    }
    const [left, right] = [stride > 0 ? 1 : 0, stride < 0 ? 1 : 0];
    return [
      [1, 10 + left, 2, 4, 'bodyDim'], [11, 10 + right, 2, 4, 'bodyDim'], [1, 14 + left, 2, 1, 'metal'], [11, 14 + right, 2, 1, 'metal'],
    ];
  },
};

/** @param {Look} look @returns {readonly Patch[]} */
function faceOf({ facing, awake, gaze: [right, down], breath }) {
  if (facing === 'back') {
    return [[4, 3 + breath, 6, 1, 'bodyDim'], [4, 5 + breath, 6, 1, 'bodyDim']];
  }
  if (facing === 'front') {
    return [
      [4, 3 + breath, 6, 4, 'face'],
      ...[5, 8].map((eye) => /** @type {Patch} */ (awake
        ? [eye + right, 4 + breath + down, 1, 2, 'eye']
        : [eye === 5 ? 4 : 8, 5 + breath, 2, 1, 'lid'])),
    ];
  }
  const [side, eye, ear] = facing === 'right' ? [7, 9, 4] : [3, 4, 9];
  return [[side, 3 + breath, 4, 4, 'face'], [eye, 4 + breath, 1, 2, 'eye'], [ear, 4 + breath, 1, 2, 'bodyDim']];
}

/** @param {Look} look @returns {readonly Patch[]} */
function bodyOf({ facing, breath }) {
  const back = /** @type {readonly Patch[]} */ ([[5, 11 + breath, 4, 3, 'bodyDim'], [6, 12 + breath, 2, 1, 'bodyLit']]);
  return [
    [3, 9 + breath, 8, 7 - breath, 'line'], [4, 10 + breath, 6, 5 - breath, 'body'], [4, 10 + breath, 6, 1, 'bodyLit'],
    ...(facing === 'back' ? back : facing === 'front' ? [/** @type {Patch} */ ([6, 12, 2, 2, 'bodyDim'])] : []),
  ];
}

/** How far the corner of an agent's picture is from the point between the feet. */
export const AGENT_CORNER = Object.freeze({ x: -7, y: -19 });

/**
 * An agent.
 * @param {Look} look
 * @returns {readonly Patch[]}
 */
export function agent(look) {
  const { breath } = look;
  return [
    [2, 18, 10, 2, 'shade'],
    ...legsOf(look),
    ...bodyOf(look),
    ...ARMS[look.arms](look),
    [3, breath, 8, 9, 'line'], [2, 1 + breath, 10, 7, 'line'], [3, 1 + breath, 8, 7, 'body'], [3, 1 + breath, 8, 1, 'bodyLit'],
    [6, -2 + breath, 2, 2, 'line'], [6, -4 + breath, 2, 2, 'bulb'],
    ...faceOf(look),
  ];
}

/** How far the corner of a helper's picture is from the point between the feet. */
export const HELPER_CORNER = Object.freeze({ x: -4, y: -11 });

/**
 * A helper: the same creature, half as large. It hops while it works.
 * @param {number} beat
 * @returns {readonly Patch[]}
 */
export function helper(beat) {
  const hop = beat % 2;
  return [
    [0, 11, 8, 1, 'shade'], [3, -hop, 1, 2, 'line'], [3, -1 - hop, 1, 1, 'bulb'],
    [1, 2 - hop, 6, 4, 'body'], [2, 3 - hop, 4, 2, 'face'], [2, 3 - hop, 1, 1, 'eye'], [5, 3 - hop, 1, 1, 'eye'],
    [1, 7 - hop, 6, 3, 'line'], [1, 10, 2, 1, 'line'], [5, 10, 2, 1, 'line'],
  ];
}

/** What a sign over a head says. @typedef {import('./agents-crew.js').Want | 'sleep'} Sign */

/** @typedef {import('./office-pixels.js').Patch<'ground' | 'mark'>} SignPatch */

/** What is on each sign, a dot for each `x`. @type {Readonly<Record<import('./agents-crew.js').Want, readonly string[]>>} */
const MARKS = Object.freeze({
  answer: [' xxx ', 'x   x', '   x ', '  x  ', '     ', '  x  '],
  help: ['  x  ', '  x  ', '  x  ', '  x  ', '     ', '  x  '],
  look: ['     ', '    x', '   x ', 'x x  ', ' x   ', '     '],
});

/** @param {number} at @returns {readonly SignPatch[]} */
const sleep = (at) => [0, 5].flatMap((later) => {
  const up = Math.floor((at / 420 + later) % 10);
  const right = 11 + (later === 0 ? 0 : 2) + Math.floor(up / 4);
  return /** @type {SignPatch[]} */ ([[right, 13 - up, 3, 1, 'mark'], [right + 1, 14 - up, 1, 1, 'mark'], [right, 15 - up, 3, 1, 'mark']]);
});

/** How far the corner of a sign is from the point between the feet. */
export const SIGN_CORNER = Object.freeze({ x: -6, y: -37 });

/**
 * The sign over a head.
 * @param {Sign} sign
 * @param {number} at the moment, in milliseconds
 * @returns {readonly SignPatch[]}
 */
export function signOver(sign, at) {
  if (sign === 'sleep') {
    return sleep(at);
  }
  const lift = -(Math.floor(at / 520) % 2);
  return [
    [1, lift, 11, 12, 'ground'], [0, 1 + lift, 13, 10, 'ground'], [5, 12 + lift, 3, 1, 'ground'], [6, 13 + lift, 1, 1, 'ground'],
    ...MARKS[sign].flatMap((row, line) => Array.from(row).flatMap((dot, across) => (
      dot === 'x' ? [/** @type {SignPatch} */ ([4 + across, 3 + line + lift, 1, 1, 'mark'])] : []
    ))),
  ];
}
