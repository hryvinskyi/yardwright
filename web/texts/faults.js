// @ts-check
/** What is wrong with the texts of a language, held to those of the scripts. */

/** @typedef {import('../src/translation.js').Texts} Texts */

/** The values a text leaves a place for. @param {string} text */
const placesOf = (text) => [...text.matchAll(/\{(\w+)\}/g)].map(([, name]) => name).sort().join();

/**
 * @param {string} language
 * @param {Texts} texts its own, by the English ones
 * @param {Pick<import('./found-in.js').Found, 'texts' | 'counted'>} found in all scripts
 * @returns {string[]}
 */
export function faultsOf(language, texts, { texts: all, counted }) {
  const amounts = new Intl.PluralRules(language).resolvedOptions().pluralCategories;
  const missing = [...new Set(all)].filter((text) => !Object.hasOwn(texts, text)).map((text) => `not translated: ${text}`);
  const wrong = Object.entries(texts).flatMap(([text, own]) => {
    if (!all.includes(text)) {
      return [`in no script: ${text}`];
    }
    if ((typeof own === 'object') !== counted.includes(text)) {
      return [`${typeof own === 'object' ? 'has a text for each amount, and depends on none' : 'has one text for all amounts'}: ${text}`];
    }
    if (typeof own === 'object' && !text.includes('{count}')) {
      return [`goes by an amount that it does not tell: ${text}`];
    }
    const forms = typeof own === 'object' ? amounts.map((amount) => own[amount]) : [own];
    return forms.some((form) => form === undefined || placesOf(form) !== placesOf(text)) ? [`lacks an amount or a value: ${text}`] : [];
  });
  return [...missing, ...wrong];
}
