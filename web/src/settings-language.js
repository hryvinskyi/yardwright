// @ts-check
/**
 * The choice of the language of the pages. A language is named, and what follows from choosing it is said, in that
 * language, so that whoever cannot read the page finds theirs.
 */

import { h } from './preact.js';
import { oneOf } from './settings-choices.js';
import { tr } from './translate.js';

/** @typedef {import('./page-language.js').Language} Choice */
/** @typedef {Pick<import('./page-language.js').PageLanguage, 'chosen' | 'choose' | 'isChanged' | 'readAgain'>} Language */

/** @type {readonly { value: Choice, label: string, lang?: string }[]} */
const LANGUAGES = Object.freeze([
  { value: 'browser', label: tr('As the browser asks') },
  { value: 'en', label: 'English', lang: 'en' },
  { value: 'uk', label: 'Українська', lang: 'uk' },
]);

/** What a choice comes to, and the button that has this page follow it. @type {Readonly<Record<Choice, { says: string, again: string, lang?: string }>>} */
const NEXT = Object.freeze({
  browser: { says: tr('The pages you open from now on are in the language that your browser asks for.'), again: tr('Show this page in it too') },
  en: { says: 'The pages you open from now on are in English.', again: 'Show this page in English too', lang: 'en' },
  uk: { says: 'Сторінки, які ви відкриєте далі, будуть українською.', again: 'Показати українською й цю', lang: 'uk' },
});

/** @param {{ language: Language }} props */
export function PageLanguage({ language }) {
  const chosen = language.chosen();
  const { says, again, lang } = NEXT[chosen];
  const isChanged = language.isChanged();
  return [
    oneOf({ legend: tr('Language'), name: 'language', value: chosen, options: LANGUAGES, pick: language.choose }),
    h('p', { key: 'next', role: 'status', lang }, isChanged ? says : ''),
    isChanged ? h('p', { key: 'again' }, h('button', { type: 'button', class: 'btn', lang, onClick: language.readAgain }, again)) : null,
    h('p', { key: 'stays', class: 'hint' }, tr('The help, what is new and the mail that yw sends are in English.')),
  ];
}
