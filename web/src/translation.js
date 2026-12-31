// @ts-check
/**
 * How a text of the pages reads in a language. The code holds the English text, and a language holds its own
 * for each of them; one it does not hold stays English. `{name}` in a text stands for a value that is given
 * beside it.
 */

/** A text for each amount that the language tells apart. @typedef {Partial<Record<Intl.LDMLPluralRule, string>>} Forms */
/** What an English text is in a language. @typedef {Readonly<Record<string, string | Forms>>} Texts */

/**
 * The names a text leaves a place for.
 * @template {string} T
 * @typedef {T extends `${string}{${infer Name}}${infer Rest}` ? Name | NamesIn<Rest> : never} NamesIn
 */

/**
 * What is given beside a text: nothing where it leaves no place.
 * @template {string} N
 * @template V
 * @typedef {[N] extends [never] ? [] : [values: Readonly<Record<N, V>>]} Beside
 */

/** @typedef {string | number} Value */

const PLACE = /\{(\w+)\}/;

/**
 * @param {string} language as the page names it, like `uk`
 * @param {Texts} texts
 */
export function translationIn(language, texts) {
  const amounts = new Intl.PluralRules(language);
  // American English has a comma before the last name of a list.
  const listing = language === 'en' ? 'en-GB' : language;
  /** @param {string} text @param {Intl.LDMLPluralRule} [amount] */
  const own = (text, amount = 'other') => {
    const found = Object.hasOwn(texts, text) ? texts[text] : undefined;
    return typeof found === 'object' ? found[amount] : found;
  };
  /**
   * The text with each place filled, in pieces: every second one is a value.
   * @template V
   * @param {string} text @param {Readonly<Record<string, V>>} values @returns {(string | V | undefined)[]}
   */
  const filled = (text, values) => text.split(PLACE).map((piece, at) => (at % 2 === 0 ? piece : values[piece]));

  return {
    /** @template {string} const T @param {T} text @param {Beside<NamesIn<T>, Value>} beside @returns {string} */
    tr: (text, ...[values]) => filled(own(text) ?? text, values ?? {}).join(''),

    /**
     * As `tr`, for a text that other languages say in more than one way: the word of what it is about sets the
     * uses apart.
     * @param {string} about @param {string} text
     */
    trOf: (about, text) => own(`${text} [${about}]`) ?? text,

    /**
     * As `tr`, in pieces, for a value that is drawn and not written.
     * @template {string} const T
     * @template {Readonly<Record<NamesIn<T>, unknown>>} V
     * @param {T} text @param {V & Record<Exclude<keyof V, NamesIn<T>>, never>} values
     * @returns {(string | V[keyof V] | undefined)[]}
     */
    trWith: (text, values) => filled(own(text) ?? text, values).filter((piece) => piece !== ''),

    /**
     * A text that depends on an amount, which `{count}` stands for in it.
     * @template {string} const T
     * @param {string} one the English text for one
     * @param {T} many the English text for any other amount; the other languages know it by this one
     * @param {number} count
     * @param {Beside<Exclude<NamesIn<T>, 'count'>, Value>} beside
     * @returns {string}
     */
    trCount: (one, many, count, ...[values]) => filled(
      own(many, amounts.select(count)) ?? (count === 1 ? one : many),
      { ...values, count },
    ).join(''),

    /** A number as the language writes it. @param {number} value @param {Intl.NumberFormatOptions} [form] */
    trNumber: (value, form) => new Intl.NumberFormat(language, form).format(value),

    /** Names in a row, as in `a, b and c`. @param {readonly string[]} names */
    trList: (names) => new Intl.ListFormat(listing, { type: 'conjunction' }).format(names),

    /** Names of which one is meant, as in `a, b or c`. @param {readonly string[]} names */
    trAnyOf: (names) => new Intl.ListFormat(listing, { type: 'disjunction' }).format(names),
  };
}
