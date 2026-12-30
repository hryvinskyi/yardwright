// @ts-check
/**
 * What was typed into the forms of the board and is not made yet, and what each form sent last to make
 * something new. The words of a comment, of a note about a run, of a new item, of a change of an item and
 * those to an agent, a reviewer or a member are kept in the tab, so that they outlive a reload, a visit to
 * another page and signing in again; the rest lasts as long as the page does. Files are not kept, only how
 * many were chosen: the next page tells that they are gone.
 */

import { count, flag, list, nullable, record, text } from './shape.js';
import { tabKeep } from './tab-keep.js';

/** @typedef {import('./kanban-requests.js').Ask} Ask */
/** @typedef {import('./kanban-filled.js').Entries} Entries */

/** A form of the board: what it asks for, and what tells it from every other. @typedef {{ ask: Ask, key: string }} Form */

/**
 * What a form sent last to make something new.
 * @typedef {object} Making
 * @property {string} told what was sent, which goes under the same key again
 * @property {Entries} entries what the form was filled with then
 * @property {string} key
 * @property {number} unheard how many of its sendings got no answer
 * @property {boolean} whole whether the words make all of it: files are not kept with them
 */

/**
 * What stands in a form.
 * @typedef {object} Kept
 * @property {Entries} entries
 * @property {Making | null} making
 * @property {number} files how many files are chosen in it
 * @property {number} gone how many were chosen on an earlier page, and in whose place none was chosen since
 */

/** The forms whose words are kept in the tab. @type {ReadonlySet<Ask>} */
const LASTING = new Set(/** @type {const} */ (['note', 'edit-note', 'note-run', 'tell', 'ask-review', 'go-back', 'new', 'edit', 'write']));

/** The fields a person writes in; the others are picked, ticked or filled in for them. */
const WORDS = new Set(['text', 'title', 'summary', 'body']);

/** @type {Readonly<Kept>} */
const NOTHING = Object.freeze({ entries: [], making: null, files: 0, gone: 0 });

/** What the names of the texts kept in the tab begin with. */
export const DRAFTS = 'yw.draft.';

/** @param {Pick<Form, 'key'>} form */
const placeOf = ({ key }) => `${DRAFTS}${key}`;

/** Whether somebody wrote words there, and not only picked something beside them. @param {Entries} entries */
const hasWords = (entries) => entries.some(([name, value]) => WORDS.has(name) && value.trim() !== '');

/** @type {import('./shape.js').Parse<readonly [string, string]>} */
const entry = (value, path) => {
  const [name, given] = list(text)(value, path);
  return [text(name, `${path}[0]`), text(given, `${path}[1]`)];
};

/** @type {import('./shape.js').Parse<Making>} */
const making = (value, path) => {
  const raw = record(value, path);
  return {
    told: text(raw.told, `${path}.told`),
    entries: list(entry)(raw.entries, `${path}.entries`),
    key: text(raw.key, `${path}.key`),
    unheard: count(raw.unheard, `${path}.unheard`),
    whole: flag(raw.whole, `${path}.whole`),
  };
};

/** What a tab kept of a form; nothing where it is not what a form keeps. @param {string | null} kept @returns {Kept} */
function keptIn(kept) {
  if (kept === null) {
    return NOTHING;
  }
  try {
    const raw = record(JSON.parse(kept), '$');
    return {
      entries: list(entry)(raw.entries, '$.entries'),
      making: nullable(making)(raw.making, '$.making'),
      files: 0,
      gone: count(raw.files, '$.files'),
    };
  } catch {
    return NOTHING;
  }
}

/**
 * What a tab keeps of a form, `null` for nothing. Where no words stand, there is nothing to go on with:
 * files that are gone already were told of, so only those chosen now are kept count of.
 * @param {Kept} kept
 * @returns {string | null}
 */
const written = ({ entries, making: last, files, gone }) => (hasWords(entries) || files > 0
  ? JSON.stringify({ entries, making: last, files: files > 0 ? files : gone })
  : null);

/**
 * @param {object} deps
 * @param {() => import('./tab-keep.js').Texts} deps.storage where the tab keeps things
 */
export function createDrafts({ storage }) {
  const tab = tabKeep(storage);
  /** @type {Map<string, Kept>} */
  const forms = new Map();

  /** @param {Form} form @returns {Kept} */
  const of = (form) => {
    const known = forms.get(form.key);
    if (known !== undefined) {
      return known;
    }
    const kept = LASTING.has(form.ask) ? keptIn(tab.read(placeOf(form))) : NOTHING;
    forms.set(form.key, kept);
    if (kept.gone > 0) {
      tab.write(placeOf(form), written(kept));
    }
    return kept;
  };

  /** @param {Form} form @param {Partial<Kept>} change */
  const set = (form, change) => {
    const kept = { ...of(form), ...change };
    forms.set(form.key, kept);
    if (LASTING.has(form.ask)) {
      tab.write(placeOf(form), written(kept));
    }
  };

  return {
    /** What was typed into a form. @param {Form} form @returns {Entries} */
    entries: (form) => of(form).entries,

    /** Whether words stand in a form that nobody sent, or nobody heard of. @param {Form} form */
    hasWords: (form) => hasWords(of(form).entries),

    /**
     * The names of the forms of a request that words stand in, of those whose name begins so.
     * @param {Ask} ask
     * @param {string} start
     * @returns {readonly string[]}
     */
    named(ask, start) {
      const inTab = LASTING.has(ask) ? tab.named(placeOf({ key: start })).map((name) => name.slice(DRAFTS.length)) : [];
      const known = new Set([...forms.keys(), ...inTab]);
      return [...known].filter((key) => key.startsWith(start) && hasWords(of({ ask, key }).entries));
    },

    /** @param {Form} form @param {Entries} entries */
    keep: (form, entries) => set(form, { entries }),

    /** How many files were chosen in a form on an earlier page, and are to be chosen again. @param {Form} form */
    filesGone: (form) => of(form).gone,

    /**
     * Notes how many files are chosen in a form now. Those of an earlier page are asked for until that
     * changes: a paste of text and a file that is refused choose none.
     * @param {Form} form
     * @param {number} files
     */
    withFiles(form, files) {
      if (files !== of(form).files) {
        set(form, { files, gone: 0 });
      }
    },

    /** What a form sent last to make something new. @param {Form} form */
    making: (form) => of(form).making,

    /** Whether the words are others by now than those the form sent last. @param {Form} form */
    isChanged(form) {
      const { entries, making: last } = of(form);
      return last !== null && JSON.stringify(entries) !== JSON.stringify(last.entries);
    },

    /**
     * Notes that a form is sent to make something new, before it goes.
     * @param {Form} form
     * @param {Pick<Making, 'told' | 'key' | 'whole'>} sent
     */
    going(form, sent) {
      const { making: last, entries } = of(form);
      set(form, { making: { ...sent, entries, unheard: (last?.key === sent.key ? last.unheard : 0) + 1 } });
    },

    /** Notes that the last sending of a form was refused, so that nothing was made by it. @param {Form} form */
    refused(form) {
      const { making: last } = of(form);
      if (last !== null) {
        set(form, { making: { ...last, unheard: last.unheard - 1 } });
      }
    },

    /**
     * Notes that what stands in a form was made. The form shows it until it is read back; a page opened
     * from now on does not.
     * @param {Form} form
     */
    made(form) {
      tab.write(placeOf(form), null);
    },

    /** @param {Form} form */
    forget(form) {
      forms.set(form.key, NOTHING);
      if (LASTING.has(form.ask)) {
        tab.write(placeOf(form), null);
      }
    },
  };
}
