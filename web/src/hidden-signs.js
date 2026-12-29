// @ts-check
/**
 * Signs that a person does not see in a text, or that change the order or the lines of those they do: the
 * ones that Unicode has a reader ignore, the separators of lines and paragraphs, and the marks of an
 * annotation. A text that has one may not read as it runs.
 */

const HIDDEN = /[\p{Default_Ignorable_Code_Point}\u2028\u2029\ufff9-\ufffb]/u;

/** @param {string} text */
export const hasHiddenSigns = (text) => HIDDEN.test(text);
