// @ts-check
/**
 * What can be taken in every field of a page that a person writes several lines in: each source says what is
 * called at the caret and what that can mean, and one list under the field shows it. `Enter`, `Tab` or a
 * press takes a row, the arrows go through them, and `Escape` puts the list away for what is typed there. A
 * row that is too long for the field is not taken: the browser would cut it. The list is there only while it
 * is shown, and neither its coming nor its going moves the focus.
 */

import { areSameRows, shownList, sightOf } from './offer-list.js';
import { putIn } from './put-in.js';
import { keyAct, overBy } from './text-at.js';

/** @typedef {import('./offer-list.js').Row} Row */

/**
 * What a source has for what is called at a caret.
 * @typedef {object} Offer
 * @property {number} at where that begins, up to the caret
 * @property {string} typed what tells it from the rest of the source
 * @property {string} label what the list is called
 * @property {readonly Row[]} rows
 * @property {string} line what is said beneath them
 * @property {boolean} waits whether there can be more in a moment, so that the list stays without a row
 */

/**
 * @typedef {object} Source
 * @property {(field: HTMLTextAreaElement, data: string | null) => void} typed hears that something was
 *   typed into a field, and the characters where they are known
 * @property {(field: HTMLTextAreaElement) => void} look has what is called at the caret looked for
 * @property {(field: HTMLTextAreaElement) => Offer | null} offered `null` where nothing is called
 * @property {(field: HTMLTextAreaElement) => void} putAway offers nothing more for what is called at the caret
 * @property {(shown: HTMLTextAreaElement | null) => boolean} seenAgain hears that the page is in sight again,
 *   with the field whose list is shown; answers whether that has to be looked at anew
 */

/**
 * What a source has of the list.
 * @typedef {object} OfferDesk
 * @property {(field: HTMLTextAreaElement) => void} show shows what is offered there now
 * @property {() => void} renew shows what is offered now where a list is shown
 */

/**
 * @typedef {Offer & {
 *   field: HTMLTextAreaElement, list: import('./offer-list.js').ShownList, watch: MutationObserver,
 * }} Shown
 */

/** Whether something can be put into what an event is about. @param {EventTarget | null} target @returns {target is HTMLTextAreaElement} */
const isWritable = (target) => target instanceof HTMLTextAreaElement && !target.readOnly;

/**
 * @param {Document} doc
 * @param {(desk: OfferDesk) => readonly Source[]} sourcesFrom the first that has something is the one shown
 * @returns {void}
 */
export function mountFieldOffer(doc, sourcesFrom) {
  /** @type {Shown | null} */
  let shown = null;
  /** The key that took a row or closed the list, while it can be held still. @type {string | null} */
  let spent = null;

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
    if (row.goesOn) {
      return;
    }
    // The words can end with a name themselves.
    sources.forEach((source) => source.putAway(field));
    close();
    row.act?.();
  };

  /**
   * Shows what is offered at the caret, or nothing where there is nothing to take and no more to come.
   * @param {HTMLTextAreaElement} field
   */
  const show = (field) => {
    const offer = sources.reduce((/** @type {Offer | null} */ found, source) => found ?? source.offered(field), null);
    if (offer === null || (offer.rows.length === 0 && !offer.waits)) {
      close();
      return;
    }
    const { at, typed, label, rows, line } = offer;
    const before = shown?.field === field && shown.at === at && shown.label === label ? shown : null;
    if (before?.typed === typed && before.line === line && areSameRows(before.rows, rows)) {
      shown = { ...before, rows };
      before.list.place();
      return;
    }
    // The mark stays on its row while what is typed does, also when others come before it.
    const held = before?.typed === typed ? before.rows[before.list.marked()]?.key : undefined;
    if (before === null) {
      close();
    }
    const list = before?.list ?? shownList(field, label, at, take);
    const watch = before?.watch ?? new MutationObserver(() => {
      if (!field.isConnected || !list.isThere()) {
        close();
      }
    });
    if (before === null) {
      watch.observe(doc.body, { childList: true, subtree: true });
    }
    shown = { ...offer, field, list, watch };
    list.fill(rows, Math.max(0, rows.findIndex(({ key }) => key === held)), line);
  };

  /** @param {HTMLTextAreaElement} field */
  const look = (field) => {
    sources.forEach((source) => source.look(field));
    show(field);
  };

  const sources = sourcesFrom({
    show,
    renew: () => {
      if (shown !== null) {
        show(shown.field);
      }
    },
  });

  /** @param {Event} event */
  const lookAt = (event) => {
    const { target } = event;
    if (!isWritable(target)) {
      return;
    }
    if (event instanceof InputEvent) {
      sources.forEach((source) => source.typed(target, event.data));
    }
    look(target);
  };
  ['input', 'keyup', 'click'].forEach((type) => doc.addEventListener(type, lookAt));

  // Heard before the field, its form and its window: a key of the list is nobody else's.
  doc.addEventListener('keydown', (event) => {
    if (event.repeat && event.key === spent) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    spent = null;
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
      return;
    }
    if (act.kind === 'take') {
      take(act.index);
    } else {
      const { field } = shown;
      sources.forEach((source) => source.putAway(field));
      close();
    }
    // Held a moment too long, the key would do in the field, to its window or in the next list what it does
    // there.
    spent = event.key;
  }, { capture: true });

  doc.addEventListener('focusout', (event) => {
    if (event.target === shown?.field) {
      close();
    }
  });
  doc.addEventListener('visibilitychange', () => {
    if (doc.hidden) {
      return;
    }
    const field = shown?.field ?? null;
    if (sources.map((source) => source.seenAgain(field)).includes(true) && field !== null) {
      look(field);
    }
  });
  // What the field stands in can scroll by itself while a person types: the list goes along until the field
  // is out of sight.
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
