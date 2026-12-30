// @ts-check
/**
 * What a person can call by `@` in every field they write several lines in: their saved texts, and under
 * them the files of a repository in a field that names whose files it is about. `@` and the first letters of
 * a name offer those they can mean, and one is put in place of its name. A field with `data-no-texts` has
 * none.
 */

import { whoseFiles } from './files-place.js';
import { fileRow, textRow } from './offer-list.js';
import { namesTyped, offeredFor } from './text-at.js';
import { tr } from './translate.js';

/**
 * The files a person can call.
 * @typedef {object} FilesDesk
 * @property {import('./machine-files.js').MachineFiles['seek']} seek
 * @property {(whose: import('./files-place.js').Whose, typed: string) => import('./machine-files.js').Offered | null} offered
 *   `null` while nothing is known
 */

/** @typedef {Pick<import('./saved-texts.js').SavedTexts, 'known' | 'refresh' | 'outdated'>} Texts */

/**
 * @param {Document} doc
 * @param {Texts} saved
 * @param {(onChange: () => void) => FilesDesk} filesFrom has it told when something else can be offered
 * @param {Pick<import('./field-offer.js').OfferDesk, 'show'>} desk
 * @returns {import('./field-offer.js').Source}
 */
export function textSource(doc, saved, filesFrom, { show }) {
  const names = namesTyped();
  /** The name that was asked about last. @type {{ field: HTMLTextAreaElement, at: number } | null} */
  let asked = null;

  /** @param {HTMLTextAreaElement} field */
  const nameIn = (field) => ('noTexts' in field.dataset ? null : names.of(field));

  /**
   * Has the files looked for that a name can mean.
   * @param {HTMLTextAreaElement} field
   * @param {string} typed
   * @param {boolean} isNew
   */
  const seek = (field, typed, isNew) => {
    const whose = whoseFiles(field.dataset);
    if (whose !== null) {
      files.seek(whose, typed, isNew);
    }
  };

  const files = filesFrom(() => {
    // Only for who still stands at the name that was asked about.
    const now = asked !== null && doc.activeElement === asked.field ? nameIn(asked.field) : null;
    if (asked !== null && now !== null && now.at === asked.at) {
      seek(asked.field, now.typed, false);
      show(asked.field);
    }
  });

  return {
    typed(field, data) {
      if (data?.endsWith('@')) {
        names.begun(field);
        asked = null;
      }
    },

    look(field) {
      const name = nameIn(field);
      if (name === null) {
        asked = null;
        return;
      }
      const isNew = asked?.field !== field || asked.at !== name.at;
      if (isNew) {
        asked = { field, at: name.at };
        saved.refresh().then(() => {
          // Only for who still stands at a name.
          if (doc.activeElement === field && nameIn(field) !== null) {
            show(field);
          }
        });
      }
      seek(field, name.typed, isNew);
    },

    offered(field) {
      const name = nameIn(field);
      if (name === null) {
        return null;
      }
      const { at, typed } = name;
      const whose = whoseFiles(field.dataset);
      const named = whose === null ? null : files.offered(whose, typed);
      return {
        at,
        typed,
        label: whose === null ? tr('Saved texts') : tr('Saved texts and files'),
        rows: [
          ...offeredFor(saved.known(), typed).map(textRow),
          ...(named?.files ?? []).map((file) => fileRow(file, field.value.charAt(at - 1))),
        ],
        line: named?.line ?? '',
        waits: named?.waits === true,
      };
    },

    putAway: names.putAway,

    // Another tab can have changed the texts meanwhile. A machine is asked nothing for a page out of sight,
    // so a list that waits for it has it asked again.
    seenAgain(shown) {
      asked = null;
      saved.outdated();
      return shown !== null && whoseFiles(shown.dataset) !== null;
    },
  };
}
