// @ts-check
/**
 * Who is in the office and where, from moment to moment. A newcomer comes in through the door, one
 * whose work moved on walks to the room for it, and one with no work left goes out. Nobody sees what
 * happened before the office was opened, so those who are there first are at their places at once.
 * Pure but for what it remembers: time comes from outside, and nothing is left to chance.
 */

import { wayTo } from './office-plan.js';

/** @typedef {import('./office-plan.js').Plan} Plan */
/** @typedef {import('./office-plan.js').Point} Point */
/** @typedef {import('./office-plan.js').Room} Room */
/** @typedef {import('./office-plan.js').Spot} Spot */

/**
 * Somebody who belongs in the office now.
 * @typedef {object} Guest
 * @property {string} key names them for good
 * @property {Room} place
 * @property {string | null} reviews the key of the one whose work they review
 */

/**
 * One of them as they are at this moment.
 * @template {Guest} G
 * @typedef {object} Figure
 * @property {G} guest
 * @property {number} seed a number of their own, so that no two move alike
 * @property {number} x
 * @property {number} y
 * @property {import('./office-plan.js').Facing} facing while they walk
 * @property {Spot} spot where they are or go
 * @property {readonly Point[]} way what they still walk; empty for one who is there
 * @property {Spot | null} seat the spot kept for them while they are away from it for a coffee
 * @property {boolean} leaves whether they go out for good
 * @property {number} rests how long they stay where they are before the next coffee, in milliseconds
 */

/** How fast they walk, in the office's pixels a second. */
const SPEED = 62;

/** How long a coffee takes, and how soon to look again when somebody else has one, in milliseconds. */
const COFFEE_MS = 7000;
const QUEUE_MS = 3000;

/** The shortest time between two coffees, in milliseconds. */
const BETWEEN_MS = 9000;

/** A number from 0 to 996 that a text always gives. @param {string} text */
const numberOf = (text) => Array.from(text).reduce((sum, letter) => (sum * 31 + (letter.codePointAt(0) ?? 0)) % 997, 7);

/**
 * An office with nobody in it yet.
 * @template {Guest} G
 * @param {Plan} plan
 */
export function openOffice(plan) {
  /** @type {Map<string, Figure<G>>} */
  const figures = new Map();
  let isOpen = false;

  /** @param {Figure<G>} figure @param {Spot} spot @param {boolean} atOnce */
  const send = (figure, spot, atOnce) => {
    const way = atOnce ? [] : wayTo(plan, figure, spot);
    figures.set(figure.guest.key, { ...figure, spot, way, ...(way.length === 0 ? { x: spot.x, y: spot.y } : {}) });
  };

  /** The spot a guest has in the room their work puts them in now. @param {Guest} guest @returns {Spot | null} */
  const seatOf = ({ key, place }) => {
    const figure = figures.get(key);
    return figure === undefined || figure.leaves || figure.guest.place !== place ? null : figure.seat ?? figure.spot;
  };

  /**
   * The spots of the guests there is one for, by their keys: those who have one keep it, the others
   * take the free ones in their order, and whoever reviews the work of another is at the spot across
   * from theirs.
   * @param {readonly G[]} guests
   * @returns {ReadonlyMap<string, Spot>}
   */
  const seatsOf = (guests) => {
    /** @type {Map<string, Spot>} */
    const seats = new Map();
    const workers = guests.filter(({ reviews }) => reviews === null);
    for (const guest of workers) {
      const seat = seatOf(guest);
      if (seat !== null) {
        seats.set(guest.key, seat);
      }
    }
    const taken = new Set(seats.values());
    for (const { key, place } of workers) {
      const free = seats.has(key) ? undefined : plan.spots[place].find((spot) => spot.reviews === null && !taken.has(spot));
      if (free !== undefined) {
        seats.set(key, free);
        taken.add(free);
      }
    }
    for (const { key, place, reviews } of guests) {
      const work = reviews === null ? undefined : seats.get(reviews);
      const across = work === undefined ? undefined : plan.spots[place].find((spot) => spot.reviews === work.id);
      if (across !== undefined) {
        seats.set(key, across);
      }
    }
    return seats;
  };

  /** @param {Figure<G>} figure @param {number} ms @returns {Figure<G>} */
  const walked = (figure, ms) => {
    let { x, y, facing } = figure;
    const way = [...figure.way];
    let left = (SPEED * ms) / 1000;
    for (let [to] = way; to !== undefined && left > 0; [to] = way) {
      const [dx, dy] = [to.x - x, to.y - y];
      const far = Math.hypot(dx, dy);
      facing = Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? 'right' : 'left') : (dy > 0 ? 'front' : 'back');
      if (far <= left) {
        ({ x, y } = to);
        way.shift();
        left -= far;
      } else {
        x += (dx / far) * left;
        y += (dy / far) * left;
        left = 0;
      }
    }
    return { ...figure, x, y, facing, way };
  };

  /** One at rest goes for a coffee now and then, one at a time, and back. @param {Figure<G>} figure @param {number} ms */
  const rested = (figure, ms) => {
    const rests = figure.rests - ms;
    if (rests > 0) {
      figures.set(figure.guest.key, { ...figure, rests });
    } else if (figure.seat !== null) {
      send({ ...figure, seat: null, rests: BETWEEN_MS + figure.seed * 26 }, figure.seat, false);
    } else if ([...figures.values()].some(({ spot }) => spot === plan.cup)) {
      figures.set(figure.guest.key, { ...figure, rests: QUEUE_MS });
    } else {
      send({ ...figure, seat: figure.spot, rests: COFFEE_MS }, plan.cup, false);
    }
  };

  return {
    plan,

    /** @returns {readonly Figure<G>[]} */
    figures: () => [...figures.values()],

    /**
     * Takes those who belong in the office now, as many of a room as it has spots for. They walk to
     * where they go, but for the first ones.
     * @param {readonly G[]} guests
     */
    take(guests) {
      const seats = seatsOf(guests);
      for (const figure of figures.values()) {
        if (!seats.has(figure.guest.key)) {
          send({ ...figure, seat: null, leaves: true }, plan.door, false);
        }
      }
      for (const guest of guests) {
        const { key } = guest;
        const spot = seats.get(key);
        const known = figures.get(key);
        if (known !== undefined && spot !== undefined && seatOf(guest) === spot) {
          figures.set(key, { ...known, guest });
        } else if (spot !== undefined) {
          const seed = numberOf(key);
          send({
            seed, x: plan.door.x, y: plan.door.y, facing: 'back', way: [], spot, ...known, guest, seat: null, leaves: false, rests: BETWEEN_MS + seed * 12,
          }, spot, !isOpen);
        }
      }
      isOpen = true;
    },

    /** Has everybody where they go without walking there, and those who leave gone. */
    settle() {
      for (const figure of figures.values()) {
        if (figure.leaves) {
          figures.delete(figure.guest.key);
        } else if (figure.way.length > 0) {
          send(figure, figure.spot, true);
        }
      }
    },

    /** Lets time go by. @param {number} ms */
    move(ms) {
      for (const figure of figures.values()) {
        if (figure.way.length > 0) {
          figures.set(figure.guest.key, walked(figure, ms));
        } else if (figure.leaves) {
          figures.delete(figure.guest.key);
        } else if (figure.guest.place === 'resting') {
          rested(figure, ms);
        }
      }
    },
  };
}

/**
 * An office with somebody like `G` in it.
 * @template {Guest} G
 * @typedef {{
 *   plan: Plan,
 *   figures: () => readonly Figure<G>[],
 *   take: (guests: readonly G[]) => void,
 *   settle: () => void,
 *   move: (ms: number) => void,
 * }} Office
 */
