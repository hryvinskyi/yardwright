// @ts-check
/** The first rules of a text that is typed into a form of a machine, whatever it is for. Pure. */

/** What a text breaks by itself. @typedef {'empty' | 'long' | 'character'} TextFault */

/** The longest name of an environment variable, and what none has. */
export const VARIABLE_NAME = Object.freeze({ bytes: 100, unfit: /[^A-Za-z0-9_]|^[0-9]/ });

/** @param {string} text */
export const bytesIn = (text) => new TextEncoder().encode(text).length;

/** What a text breaks that may say nothing; `null` for one that can stand. @param {string} text @param {boolean} isLong @param {RegExp | null} unfit @returns {TextFault | null} */
export const faultOfAny = (text, isLong, unfit) => {
  if (isLong) {
    return 'long';
  }
  return unfit?.test(text) ? 'character' : null;
};

/** What a text breaks that has to say something. @param {string} text @param {boolean} isLong @param {RegExp | null} unfit @returns {TextFault | null} */
export const faultOf = (text, isLong, unfit) => (/^\p{White_Space}*$/u.test(text) ? 'empty' : faultOfAny(text, isLong, unfit));
