// @ts-check
/**
 * What a person can call by `@` in every field of a page they write several lines in: their saved texts,
 * and under them the files of a repository in a field that names whose files it is about. `@` and the
 * first letters of a name show those they can mean under the field; `Enter`, `Tab` or a press puts one in
 * place of its name, the arrows go through them, and `Escape` puts the list away for that name. One that
 * is too long for the field is not put in: the browser would cut it. The list is there only while it is
 * shown. A field with `data-no-texts` has none.
 */

import { whoseFiles } from './files-place.js';
import { areSameRows, fileRow, shownList, sightOf, textRow } from './offer-list.js';
import { putIn } from './put-in.js';
import { keyAct, namesTyped, offeredFor, overBy } from './text-at.js';

/** @typedef {import('./offer-list.js').Row} Row */

/**
 * The files a person can call.
 * @typedef {object} FilesDesk
 * @property {import('./machine-files.js').MachineFiles['seek']} seek
 * @property {(whose: import('./files-place.js').Whose, typed: string) => import('./machine-files.js').Offered | null} offered
 *   `null` while nothing is known
 */

/** @typedef {Pick<import('./saved-texts.js').SavedTexts, 'known' | 'refresh' | 'outdated'>} Texts */

/** Whether anything can be called in what an event is about. @param {EventTarget | null} target @returns {target is HTMLTextAreaElement} */
const isOffered = (target) => target instanceof HTMLTextAreaElement && !target.readOnly && !('noTexts' in target.dataset);

/**
 * @typedef {object} Shown
 * @property {HTMLTextAreaElement} field
 * @property {number} at where the `@` of its name is
 * @property {string} typed
 * @property {readonly Row[]} rows those offered
 * @property {string} line what is said of them
 * @property {import('./offer-list.js').ShownList} list
 * @property {MutationObserver} watch
 */

/**
 * @param {Document} doc
 * @param {Texts} saved
 * @param {(onChange: () => void) => FilesDesk} filesFrom has it told when something else can be offered
 * @returns {void}
 */
export function mountTextOffer(doc, saved, filesFrom) {
  const names = namesTyped();
  /** @type {Shown | null} */
  let shown = null;
  /** The name that was asked about last. @type {{ field: HTMLTextAreaElement, at: number } | null} */
  let asked = null;
  /** The key that closed the list, while it can be held still. @type {string | null} */
  let closing = null;

  const close = () => {
    shown?.watch.disconnect();
    shown?.list.remove();
    shown = null;
  };

  /** @param {number} index */
  const take = (index) => {
    const row = shown?.rows[index];
    if (shown === null || row === undefined || overBy(shown.field, shown.at, row.words) > 0) {
      return;
    }
    const { field, at } = shown;
    close();
    putIn(field, at, field.selectionStart, row.words);
    // The words can end with a name themselves.
    names.putAway(field);
    close();
  };

  /**
   * Shows what a name can mean, or nothing where there is nothing to take and no more to come.
   * @param {HTMLTextAreaElement} field
   * @param {import('./text-at.js').TypedName} name
   */
  const show = (field, { at, typed }) => {
    const before = shown?.field === field && shown.at === at ? shown : null;
    const whose = whoseFiles(field.dataset);
    const named = whose === null ? null : files.offered(whose, typed);
    const rows = [
      ...offeredFor(saved.known(), typed).map(textRow),
      ...(named?.files ?? []).map((file) => fileRow(file, field.value.charAt(at - 1))),
    ];
    const line = named?.line ?? '';
    if (before?.typed === typed && before.line === line && areSameRows(before.rows, rows)) {
      before.list.place();
      return;
    }
    const isEmpty = rows.length === 0 && named?.waits !== true;
    // The mark stays on its row while the name does, also when others come before it.
    const held = before?.typed === typed ? before.rows[before.list.marked()]?.key : undefined;
    if (before === null || isEmpty) {
      close();
    }
    if (isEmpty) {
      return;
    }
    const list = before?.list ?? shownList(field, whose === null ? 'Saved texts' : 'Saved texts and files', at, take);
    const watch = before?.watch ?? new MutationObserver(() => {
      if (!field.isConnected || !list.isThere()) {
        close();
      }
    });
    if (before === null) {
      watch.observe(doc.body, { childList: true, subtree: true });
    }
    shown = { field, at, typed, rows, line, list, watch };
    list.fill(rows, Math.max(0, rows.findIndex(({ key }) => key === held)), line);
  };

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

  /** Looks at the name at the caret of a field. @param {HTMLTextAreaElement} field */
  const look = (field) => {
    const name = names.of(field);
    if (name === null) {
      asked = null;
      close();
      return;
    }
    const isNew = asked?.field !== field || asked.at !== name.at;
    if (isNew) {
      asked = { field, at: name.at };
      saved.refresh().then(() => {
        // Only for who still stands at a name.
        const now = doc.activeElement === field ? names.of(field) : null;
        if (now !== null) {
          show(field, now);
        }
      });
    }
    seek(field, name.typed, isNew);
    show(field, name);
  };

  const files = filesFrom(() => {
    // Only for who still stands at the name that was asked about.
    const now = asked !== null && doc.activeElement === asked.field ? names.of(asked.field) : null;
    if (asked !== null && now !== null && now.at === asked.at) {
      seek(asked.field, now.typed, false);
      show(asked.field, now);
    }
  });

  /** @param {Event} event */
  const lookAt = (event) => {
    const { target } = event;
    if (!isOffered(target)) {
      return;
    }
    if (event instanceof InputEvent && event.data?.endsWith('@')) {
      names.begun(target);
      asked = null;
    }
    look(target);
  };
  ['input', 'keyup', 'click'].forEach((type) => doc.addEventListener(type, lookAt));

  // Heard before the field, its form and its window: a key of the list is nobody else's.
  doc.addEventListener('keydown', (event) => {
    if (event.repeat && event.key === closing) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    closing = null;
    if (shown === null) {
      return;
    }
    if (event.target !== shown.field) {
      close();
      return;
    }
    const act = keyAct(event, shown.list.marked(), shown.rows.length);
    if (act === null) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (act.kind === 'mark') {
      shown.list.mark(act.index);
    } else if (act.kind === 'take') {
      take(act.index);
    } else {
      names.putAway(shown.field);
      close();
    }
    // Held a moment too long, the key would do in the field or to its window what it does there.
    closing = shown === null ? event.key : null;
  }, { capture: true });

  doc.addEventListener('focusout', (event) => {
    if (event.target === shown?.field) {
      close();
    }
  });
  // Another tab can have changed them meanwhile.
  doc.addEventListener('visibilitychange', () => {
    if (!doc.hidden) {
      asked = null;
      saved.outdated();
      // A machine is asked nothing for a page out of sight, so a list that waits for it has it asked again.
      if (shown !== null && whoseFiles(shown.field.dataset) !== null) {
        look(shown.field);
      }
    }
  });
  // What the field stands in can scroll by itself while a name is typed: the list goes along until the
  // field is out of sight.
  doc.addEventListener('scroll', ({ target }) => {
    if (shown === null || target === shown.field || (target instanceof Element && !target.contains(shown.field))) {
      return;
    }
    const field = shown.field.getBoundingClientRect();
    const frame = target instanceof Element ? target.getBoundingClientRect() : sightOf(doc.defaultView ?? window);
    if (field.bottom <= frame.top || field.top >= frame.bottom) {
      close();
    } else {
      shown.list.place();
    }
  }, { capture: true, passive: true });
  doc.defaultView?.visualViewport?.addEventListener('resize', () => shown?.list.place());
  doc.defaultView?.addEventListener('resize', () => shown?.list.place());
}
