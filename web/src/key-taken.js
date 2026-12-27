// @ts-check
/**
 * Whether a key is meant for something else than the page: a shortcut of the browser, a field, or what
 * lies over the page.
 */

/** What a person fills in. */
const FIELD = 'input, textarea, select, [contenteditable]:not([contenteditable="false"])';

/** What of it takes no letters: a box to tick, and one of several to choose. */
const TICK = 'input[type="checkbox"], input[type="radio"]';

/** What lies over the page and has keys of its own. */
const OVER = 'dialog[open], .menu, .columns-choice__list';

/** Whether a key goes to a field, one to tick included. @param {Pick<Event, 'target'>} event @returns {boolean} */
export const isInField = ({ target }) => target instanceof Element && target.closest(FIELD) !== null;

/** Whether a key goes to a field the person types in. @param {Pick<Event, 'target'>} event @returns {boolean} */
export const isTyped = (event) => isInField(event) && !(event.target instanceof Element && event.target.matches(TICK));

/**
 * Whether a key goes to something else than the page itself, whatever is held with it.
 * @param {KeyboardEvent} event
 * @param {Document} doc
 * @returns {boolean}
 */
export const isElsewhere = (event, doc) => event.defaultPrevented || doc.querySelector(OVER) !== null || isTyped(event);

/** @param {KeyboardEvent} event @param {Document} doc @returns {boolean} */
export const isTaken = (event, doc) => event.metaKey || event.ctrlKey || event.altKey || isElsewhere(event, doc);
