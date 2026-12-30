// @ts-check
/**
 * The name of an agent, made from the title of its task: the one or two words that say what the work
 * is about. `Filters in the order list` gives Order Filters, `Deploy: rollback can restore a wrong
 * version` gives Deploy Rollback. The words are found by their place in the sentence, not by their
 * meaning, so a name may miss the point; it is only ever shown beside the title itself.
 */

import { tr } from './translate.js';

/** @param {string} words @returns {ReadonlySet<string>} */
const setOf = (words) => new Set(words.split(' '));

/** Words that name nothing. */
const SMALL = setOf('a an the and or not no off up out one two three four five six all every each any some many few new old small large first last second newest slow busy it its this their your our own now just only so than then also itself nothing nobody place silently');

/** Words that begin the next thing a sentence speaks of. */
const ARTICLES = setOf('a an the no');

/** Words after which a title says where, for whom, when or how. */
const TURNS = setOf('to in of for on at by with under before after from as into when while between through without because via since beside below above during once that which who whose where whether if');

/** What has to be done, as the first word of a title: the name is about the thing, not the doing. */
const DOING = setOf('add allow archive archiving build cache change check clean create delete drop export find fix give group hide import improve keep let make move open print put read remove removing rename replace round save send show sort split start stop store support switch switching translate update use write');

const BEING = setOf('is are was were be been');

/** Verbs that end what a sentence is about: `An empty flow loses its trigger`. */
const SAYS = setOf('has have had cannot can could must may might should will would never always dont doesnt didnt isnt loses lose keeps keep serves reports sends comes splits fails fail grants grant shows show reads resends costs carries ignores offers opens closes stops drops returns refuses repeats repeat replaces plays takes ends talks talk uses misses breaks needs asks connects reaches resumes saves expires delivers stamps lets enters finds gets goes runs overstates copies changes adds removes creates edits picks chooses sees wants');

/** Who a sentence speaks of when it is about something else: `A customer changes the address`. */
const ANYBODY = setOf('workspace customer visitor colleague person store user buyer');

/** Words that name nothing in a Ukrainian title. */
const SMALL_UKRAINIAN = setOf('у в на до з із зі за та і й або для від при про по під над як що щоб це всі усі кожен кожна новий нова нове');

/** The longest name, in characters: about what fits under a desk of the office. */
const LONGEST = 18;

/** The topic a title begins with, before a colon, and the rest of it. */
const TOPIC = /^([^:]{2,40}):\s+(.+)$/;

/** What ends the first clause of a title. */
const CLAUSE_END = /,\s|;\s|\.\s|\s[—–(]/;

/** @param {string} word */
const low = (word) => word.toLowerCase();

/** @param {string} word */
const capital = (word) => word.slice(0, 1).toUpperCase() + word.slice(1);

/** The words of a text, without the numbers in it. @param {string} text @returns {string[]} */
const wordsOf = (text) => text
  .replace(/['’]s\b/g, '')
  .replace(/s['’](?=\s)/g, 's')
  .replace(/['’ʼ]/g, '')
  .split(/[^\p{L}\p{M}\p{N}-]+/u)
  .map((word) => word.replace(/^-+|-+$/g, ''))
  .filter((word) => word !== '' && !/^\d+$/.test(word));

/** @param {readonly string[]} words */
const fits = (words) => words.join(' ').length <= LONGEST;

/**
 * A sentence cut into what it is about, what is done to it, and where.
 * @param {readonly string[]} words
 * @returns {{ about: string[], object: string[], where: string[] }}
 */
function partsOf(words) {
  /** @type {{ about: string[], object: string[], where: string[] }} */
  const parts = { about: [], object: [], where: [] };
  /** @type {keyof typeof parts | null} */
  let to = 'about';
  let before = '';
  words.forEach((word, place) => {
    const lower = low(word);
    const isPast = /ed$/.test(lower);
    const enough = parts.about.length >= 2;
    if (place === 0 && DOING.has(lower)) {
      before = lower;
      return;
    }
    if (TURNS.has(lower)) {
      to = parts.about.length > 0 ? 'where' : to;
    } else if (to === 'about' && enough && (ARTICLES.has(lower) || lower === 'and' || BEING.has(lower))) {
      to = null;
    } else if (to === 'about' && parts.about.length > 0 && (SAYS.has(lower) || (isPast && !BEING.has(before)))) {
      to = enough ? null : 'object';
    } else if (to !== null && !SMALL.has(lower) && !BEING.has(lower) && !(to === 'object' && isPast)) {
      parts[to].push(word);
    }
    before = lower;
  });
  return parts;
}

/**
 * Whether a sentence speaks of somebody only to say something of another thing.
 * @param {readonly string[]} about
 */
const isOfAnybody = ([first = '']) => ANYBODY.has(low(first));

/** The one word a clause after a topic is about. @param {string} clause @returns {string | undefined} */
function headOf(clause) {
  const { about, object, where } = partsOf(wordsOf(clause));
  if (about.length === 0) {
    return where[0];
  }
  return about.length === 1 && object.length > 0 && isOfAnybody(about) ? object[0] : about.at(-1);
}

/** The words an English clause is about. @param {string} clause @returns {readonly string[]} */
function englishWords(clause) {
  const words = wordsOf(clause);
  const { about, object, where } = partsOf(words);
  const [thing, ...more] = about;
  if (thing === undefined) {
    return (where.length > 0 ? where : words.slice(0, 1)).slice(0, 2);
  }
  if (more.length > 0) {
    return about.slice(-2);
  }
  const [done] = object;
  if (done !== undefined) {
    return isOfAnybody(about) ? object.slice(0, 2) : [thing, done];
  }
  const [place] = where;
  if (place !== undefined) {
    return [place, thing];
  }
  const [first = ''] = words;
  return DOING.has(low(first)) ? [first, thing] : about;
}

/** The words a Ukrainian clause is about; a verb it begins with is left out. @param {string} clause @returns {readonly string[]} */
function ukrainianWords(clause) {
  const words = wordsOf(clause).filter((word) => !SMALL_UKRAINIAN.has(low(word)));
  const [first = '', ...rest] = words;
  return (rest.length > 0 && /ти(ся)?$/i.test(first) ? rest : words).slice(0, 2);
}

/**
 * The words the name is made of: the topic a title begins with, with what the rest is about, or else
 * what its first clause is about.
 * @param {string} title
 * @param {boolean} ukrainian
 * @returns {readonly string[]}
 */
function pickedOf(title, ukrainian) {
  const [, topic = '', rest = title] = TOPIC.exec(title) ?? [];
  const [clause = rest] = rest.split(CLAUSE_END);
  const about = ukrainian ? ukrainianWords(clause) : englishWords(clause);
  const over = wordsOf(topic).filter((word) => !SMALL.has(low(word)));
  const [only] = over;
  if (over.length > 1) {
    return over.slice(-2);
  }
  const noun = ukrainian ? about[0] : headOf(clause);
  return only !== undefined && noun !== undefined && low(only) !== low(noun) && fits([only, noun]) ? [only, noun] : about;
}

/** Words without those that came before in the same list. @param {readonly string[]} words @returns {readonly string[]} */
const eachOnce = (words) => words.filter((word, at) => words.findIndex((one) => low(one) === low(word)) === at);

/** The number at the end of what a task is called: 42 of `widgets#42`. @param {string} label @returns {string} */
export const numberOf = (label) => /\d+$/.exec(label)?.[0] ?? label;

/**
 * The name of the agent that works on a task.
 * @param {string} title the title of the task
 * @param {string} label what the task is called; its number stands for a title without words
 * @returns {string}
 */
export function nameOf(title, label) {
  const ukrainian = /[а-яіїєґ]/i.test(title);
  const picked = eachOnce(pickedOf(title, ukrainian));
  if (picked.length === 0) {
    return tr('Task {number}', { number: numberOf(label) });
  }
  const words = fits(picked) ? picked : [picked.reduce((longest, word) => (word.length >= longest.length ? word : longest))];
  const name = ukrainian ? capital(words.join(' ')) : words.map(capital).join(' ');
  return name.length > LONGEST ? `${name.slice(0, LONGEST - 1)}…` : name;
}
