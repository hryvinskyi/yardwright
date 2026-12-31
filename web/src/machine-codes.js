// @ts-check
/**
 * The codes of the person's machines, which the terminal of each shows. A machine has one, whatever is asked
 * of it, so the forms that need it share these. They stand in the memory of this page alone.
 */

/**
 * Why a code opened nothing: it is none; the machine has another; or the machine had this one, so the
 * command there was started again since.
 * @typedef {{ why: 'no_code' | 'not_opened' | 'restarted' }} CodeRefused
 */

/**
 * The code of a machine: what is typed; its signs, `null` before it was sent; and whether it opened
 * something.
 * @typedef {{ typed: string, signs: string | null, opens: boolean, refused: CodeRefused | null }} Code
 */

/** @type {Readonly<Code>} */
export const NO_CODE = Object.freeze({ typed: '', signs: null, opens: false, refused: null });

/** @typedef {ReturnType<typeof machineCodes>} MachineCodes */

/** The codes of a page, none of them typed yet. */
export function machineCodes() {
  /** The codes, by the checkout. @type {Map<string, Code>} */
  const codes = new Map();
  /** @param {string} listener */
  const of = (listener) => codes.get(listener) ?? NO_CODE;
  return {
    of,

    /** @param {string} listener @param {Partial<Code>} change */
    set(listener, change) {
      codes.set(listener, { ...of(listener), ...change });
    },

    /** @param {string} listener */
    forget(listener) {
      codes.delete(listener);
    },
  };
}
