// @ts-check
/**
 * How each of those in the office looks at a moment: what their hands do, where they look and what the
 * lamp on their head says. It follows from the room they are in and from what they wait for. Pure.
 */

import { STANDS } from './office-figures.js';

/** @typedef {import('./office-figures.js').Look} Look */
/** @typedef {import('./office-figures.js').Sign} Sign */
/** @typedef {import('./office-walk.js').Guest & { wants: import('./agents-crew.js').Want | null }} Worker */
/** @typedef {import('./office-walk.js').Figure<Worker>} Figure */

/** Which hand types, beat after beat. @type {readonly Look['beat'][]} */
const TYPING = [1, 2, 1, 0, 2, 1, 2, 0, 0, 1, 2, 2];

/** The feet of one who walks, step after step. @type {readonly Look['stride'][]} */
const STEPS = [0, 1, 0, -1];

/** @template T @param {readonly T[]} all @param {number} at @param {T} none */
const turn = (all, at, none) => all[Math.floor(at) % all.length] ?? none;

/** What the hands do of one who waits. @type {Readonly<Record<import('./agents-crew.js').Want, Look['arms']>>} */
const WAITING = Object.freeze({ answer: 'wave', look: 'hold', help: 'down' });

/**
 * How one looks who is at a spot of each room.
 * @type {Readonly<Record<import('./office-plan.js').Room, (figure: Figure, own: number, look: Look) => Look>>}
 */
const AT = {
  working: (_, own, look) => ({ ...look, arms: 'type', beat: turn(TYPING, own / 110, 0) }),
  checks: (_, own, look) => (own % 7000 > 5600 ? { ...look, facing: own % 14_000 > 7000 ? 'left' : 'right' } : look),
  review: ({ guest: { reviews } }, own, look) => (reviews !== null
    ? { ...look, arms: 'hold', breath: 0, gaze: [(Math.floor(own / 300) % 3) - 1, 1] }
    : look),
  needs_you: ({ guest: { wants } }, own, look) => ({
    ...look, arms: WAITING[wants ?? 'help'], beat: Math.floor(own / 260) % 2 === 0 ? 0 : 1, bulb: 'waits',
  }),
  resting: ({ seat }, _, look) => ({ ...look, bulb: 'off', awake: seat !== null }),
};

/**
 * @param {Figure} figure
 * @param {number} at the moment, in milliseconds
 * @returns {Look}
 */
export function lookOf(figure, at) {
  const { facing, spot, way, seed, guest } = figure;
  const own = at + seed * 13;
  const awake = own % 4200 >= 130;
  if (way.length > 0) {
    return { ...STANDS, facing, awake, stride: turn(STEPS, own / 130, 0) };
  }
  return AT[guest.place](figure, own, {
    ...STANDS,
    facing: spot.facing,
    sits: spot.sits,
    awake,
    breath: Math.floor(own / 900) % 2 === 0 ? 0 : 1,
    bulb: Math.floor(own / 600) % 2 === 0 ? 'on' : 'dim',
  });
}

/**
 * The sign over the head of one who waits or sleeps; none while they walk, or have a coffee.
 * @param {Figure} figure
 * @returns {Sign | null}
 */
export function signOf({ way, seat, guest: { place, wants } }) {
  if (way.length > 0) {
    return null;
  }
  return place === 'resting' ? (seat === null ? 'sleep' : null) : wants;
}
