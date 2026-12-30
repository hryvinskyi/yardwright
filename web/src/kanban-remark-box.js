// @ts-check
/**
 * The remarks a person wrote on the work of a run and did not send yet, and the one they write now.
 * The remarks are kept in the tab, so that they outlive a reload, and each goes only when its person
 * takes it away or signs out in the tab, or the server has it. With them is kept the message that said them
 * last, for as long as they are the same and nobody knows whether it was heard.
 */

import { dated, isOnStory, isSamePlace, keptIn } from './kanban-remarks.js';
import { tabKeep } from './tab-keep.js';

/** @typedef {import('./kanban-remarks.js').Remark} Remark */
/** @typedef {import('./kanban-remarks.js').Kept} Kept */

/** What is selected in a field: from one character to another. @typedef {{ start: number, end: number }} Caret */

/** What the names of the remarks kept in the tab begin with. */
export const REMARKS = 'yw.remarks.';

/** Where the remarks of a run are kept. @param {string} run */
const placeOf = (run) => `${REMARKS}${run}`;

/** What is said on one place, after what was said on it already. @param {readonly string[]} texts */
const together = (texts) => texts.filter((text) => text.trim() !== '').join('\n\n');

/** The end of a text. @param {string} text @returns {Caret} */
const endOf = ({ length }) => ({ start: length, end: length });

/**
 * @param {object} deps
 * @param {() => import('./tab-keep.js').Texts} deps.storage where the tab keeps things; when it is
 *   refused to the page, the remarks last as long as the page does
 * @param {() => void} deps.redraw
 */
export function createRemarkBox({ storage, redraw }) {
  const tab = tabKeep(storage);
  /** @type {Map<string, Kept>} */
  const box = new Map();
  /**
   * The remark that is being written on each run, what is typed of it, and where; nowhere while its
   * person is at something else. `commit` is what it is about, where the remark itself does not say.
   * @type {Map<string, { remark: Remark, typed: string, caret: Caret | null, commit: string | null }>}
   */
  const forms = new Map();

  /** @param {string} run @returns {Kept} */
  const keptOf = (run) => {
    const kept = box.get(run) ?? keptIn(tab.read(placeOf(run)));
    box.set(run, kept);
    return kept;
  };

  /** The remarks on a run; the same list until they are others. @param {string} run @returns {readonly Remark[]} */
  const of = (run) => keptOf(run).remarks;

  /** @param {string} run @param {readonly Remark[]} remarks @param {import('./kanban-remarks.js').Going | null} [going] */
  const set = (run, remarks, going = null) => {
    box.set(run, { remarks, going });
    tab.write(placeOf(run), remarks.length === 0 ? null : JSON.stringify({ remarks, going }));
  };

  /** Closes the form of a run; what was typed into it is a remark from then on. @param {string} run */
  const settle = (run) => {
    const form = forms.get(run);
    forms.delete(run);
    const text = form?.typed.trim() ?? '';
    if (form !== undefined && text !== '') {
      const written = dated({ ...form.remark, text }, form.commit);
      set(run, [...of(run).filter((one) => !isSamePlace(one, written)), written]);
    }
  };

  /** @param {string} run @param {Remark} remark @param {string} typed */
  const begin = (run, remark, typed) => {
    forms.set(run, { remark, typed, caret: endOf(typed), commit: remark.commit });
    redraw();
  };

  return {
    of,

    /** The message that said the remarks last, when nobody knows whether it was heard. @param {string} run */
    going: (run) => keptOf(run).going,

    /** Notes the message the remarks are said with, or that it was not taken. @param {string} run @param {import('./kanban-remarks.js').Going | null} going */
    setGoing(run, going) {
      set(run, of(run), going);
    },

    /** Whether anything is remarked on the story of a run, or is being written. @param {string} run */
    isOnStory(run) {
      const form = forms.get(run);
      return [...of(run), ...(form === undefined ? [] : [form.remark])].some(isOnStory);
    },

    /**
     * Notes the commit that the remarks without one are about. It is the first one told: the run may commit
     * again before they are sent. A message on its way holds them as they were.
     * @param {string} run
     * @param {string} commit
     */
    date(run, commit) {
      const form = forms.get(run);
      if (form !== undefined && form.commit === null) {
        forms.set(run, { ...form, commit });
      }
      const { remarks, going } = keptOf(run);
      if (going === null && remarks.some((remark) => remark.commit === null)) {
        set(run, remarks.map((remark) => dated(remark, commit)));
        redraw();
      }
    },

    /** The remark whose form is open; it stays the same while its person types. @param {string} run @returns {Remark | null} */
    open: (run) => forms.get(run)?.remark ?? null,

    /** What is typed into the open form. @param {string} run */
    typed: (run) => forms.get(run)?.typed ?? '',

    /** Where in the open form its person writes; `null` when they are at something else. @param {string} run */
    caret: (run) => forms.get(run)?.caret ?? null,

    /**
     * Notes where in the form of a remark its person writes, before the form is drawn anew.
     * @param {string} run
     * @param {Remark} remark
     * @param {Caret | null} caret
     */
    hold(run, remark, caret) {
      const form = forms.get(run);
      if (form?.remark === remark) {
        forms.set(run, { ...form, caret });
      }
    },

    /**
     * Opens the form of a remark. What was typed into another one is kept; the form that is open on the
     * same place stays as it is.
     * @param {string} run
     * @param {Remark} remark
     */
    write(run, remark) {
      const form = forms.get(run);
      if (form !== undefined && isSamePlace(form.remark, remark)) {
        return;
      }
      settle(run);
      begin(run, remark, remark.text);
    },

    /**
     * Adds what somebody else said on a line to the person's own remark on it, in a form they can change
     * it in: after what they are typing there, or what they kept.
     * @param {string} run
     * @param {import('./kanban-remarks.js').OnLine} at
     * @param {string} said
     */
    add(run, at, said) {
      const line = { ...at, text: '' };
      const form = forms.get(run);
      if (form !== undefined && isSamePlace(form.remark, line)) {
        // Another remark to whoever draws it: its form has a new text to show.
        begin(run, { ...form.remark }, together([form.typed, said]));
        return;
      }
      settle(run);
      const kept = of(run).find((one) => isSamePlace(one, line));
      const remark = { ...line, text: together([kept?.text ?? '', said]) };
      begin(run, remark, remark.text);
    },

    /** @param {string} run @param {string} typed */
    type(run, typed) {
      const form = forms.get(run);
      if (form !== undefined) {
        forms.set(run, { ...form, typed });
      }
    },

    /** Closes the form and keeps what was typed. @param {string} run */
    keep(run) {
      settle(run);
      redraw();
    },

    /** Closes the form and forgets what was typed. @param {string} run */
    leave(run) {
      forms.delete(run);
      redraw();
    },

    /** Takes remarks away; one that was written anew meanwhile stays. @param {string} run @param {readonly Remark[]} gone */
    drop(run, gone) {
      set(run, of(run).filter((one) => !gone.includes(one)));
      redraw();
    },
  };
}
