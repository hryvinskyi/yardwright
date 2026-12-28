// @ts-check
/** The names that a page gives to what it sends, so that the same sending repeated is known by its own. */

/**
 * Makes names that nobody else gives to a sending.
 * @param {{ crypto: Pick<Crypto, 'getRandomValues'> }} window
 * @returns {() => string}
 */
export const newKeyOf = ({ crypto }) => () => Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, '0')).join('');
