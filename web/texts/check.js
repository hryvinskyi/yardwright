// @ts-check
/**
 * Holds the texts of each language to those of the scripts, and ends with 1 when one is missing, is in no
 * script or lacks a value, or when a script has a text that no language can have. With names of scripts it lists
 * all that is not translated in them, with what stays as it is.
 */

import { readFileSync, readdirSync } from 'node:fs';
import { TEXTS as uk } from '../src/texts-uk.js';
import { faultsOf } from './faults.js';
import { foundIn } from './found-in.js';
import { untranslatedIn } from './stays.js';

const SCRIPTS = new URL('../src/', import.meta.url);

/** Whether a script can hold a text of the pages: not the vendored one, nor what holds the languages. */
const isRead = (/** @type {string} */ name) => name.endsWith('.js') && !/^(?:translat(?:e|ion)|preact|texts-.*)\.js$/.test(name);

const named = process.argv.slice(2);
const scripts = (named.length === 0 ? readdirSync(SCRIPTS).filter(isRead) : named)
  .map((name) => ({ name, ...foundIn(readFileSync(new URL(name, SCRIPTS), 'utf8')) }));

const lines = named.length === 0
  ? [
    ...scripts.flatMap(({ name, unread }) => unread.map((call) => `${name}: the text is not written out: ${call}`)),
    ...scripts.flatMap(({ name, outside }) => untranslatedIn(name, outside).map((fault) => `${name}: ${fault}`)),
    ...Object.entries({ uk }).flatMap(([language, texts]) => faultsOf(language, texts, {
      texts: scripts.flatMap((script) => script.texts),
      counted: scripts.flatMap((script) => script.counted),
    }).map((fault) => `${language}: ${fault}`)),
  ]
  : scripts.flatMap(({ name, outside }) => outside.map((text) => `${name}: ${text}`));

lines.forEach((line) => console.log(line));
process.exitCode = lines.length === 0 ? 0 : 1;
