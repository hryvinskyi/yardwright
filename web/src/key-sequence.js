// @ts-check
/**
 * Two keys pressed one after the other: `g`, then the letter of a screen. The first waits a moment for
 * the second, and any other key takes it back. Pure, over the time the keys were pressed at.
 */

/** The key that begins one. */
export const LEAD = 'g';

/** How long the first key waits for the second, in milliseconds. */
export const WAIT_MS = 1500;

/** Keys held with another one, which neither begin a sequence nor end it. */
const HELD = new Set(['Shift', 'Control', 'Alt', 'Meta', 'CapsLock']);

/** @param {string} key */
export const isHeld = (key) => HELD.has(key);

/** Whether a key writes a character: `Tab`, `Enter` and the arrows go on doing what they do. @param {string} key */
const isCharacter = (key) => [...key].length === 1;

/**
 * What a key does: `ledAt` is when the first key was pressed, `null` while none waits, and `letter`
 * the second one, once it came in time.
 * @typedef {{ ledAt: number | null, letter: string | null }} Step
 */

/**
 * @param {number | null} ledAt
 * @param {string} key
 * @param {number} at when it was pressed, in milliseconds
 * @returns {Step}
 */
export function pressed(ledAt, key, at) {
  if (isHeld(key)) {
    return { ledAt, letter: null };
  }
  if (ledAt !== null && at - ledAt <= WAIT_MS) {
    return { ledAt: null, letter: isCharacter(key) ? key : null };
  }
  return { ledAt: key === LEAD ? at : null, letter: null };
}
