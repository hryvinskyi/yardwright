// @ts-check
/** The texts of a page in the language that the server drew it in. That stays while the page does. */

import { translationIn } from './translation.js';

/** The languages beside English. @type {Readonly<Record<string, () => Promise<{ TEXTS: import('./translation.js').Texts }>>>} */
const LANGUAGES = Object.freeze({
  uk: () => import('./texts-uk.js'),
});

const language = globalThis.document?.documentElement.lang ?? 'en';
const texts = Object.hasOwn(LANGUAGES, language) ? (await LANGUAGES[language]?.())?.TEXTS : undefined;

export const { tr, trOf, trWith, trCount, trList, trAnyOf, trNumber } = translationIn(language, texts ?? {});
