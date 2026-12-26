// @ts-check
/**
 * What the parts of a page offer to the whole of it, each for as long as it stands: the keys it listens
 * to, the things it can do. They are asked for each time anew, so what is shown is what works then.
 */

/**
 * @template T
 * @typedef {object} Offers
 * @property {(things: () => readonly T[]) => () => void} offer answers how to take them back
 * @property {() => readonly T[]} all in the order they were offered
 */

/** @template T @returns {Offers<T>} */
export function createOffers() {
  /** @type {Set<() => readonly T[]>} */
  const offers = new Set();
  return {
    offer(things) {
      offers.add(things);
      return () => {
        offers.delete(things);
      };
    },
    all: () => [...offers].flatMap((things) => things()),
  };
}
