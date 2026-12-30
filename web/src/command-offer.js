// @ts-check
/**
 * What a person can do by `/` at the very beginning of a field: the field offers its actions for as long as
 * it stands, and the list under it shows those that what is typed can mean. What begins no action is words.
 * Actions are offered only for what was typed just now: a caret that is moved behind the sign of a path
 * calls nothing.
 */

import { createOffers } from './offers.js';
import { namesTyped } from './text-at.js';

/** What a field holds. @typedef {import('./text-at.js').Typed} Typed */

/**
 * The actions of a field.
 * @typedef {object} FieldActions
 * @property {Typed | null} field `null` while it is not on the page
 * @property {(typed: string) => { label: string, rows: readonly import('./offer-list.js').Row[] }} offered
 *   those that what follows the sign can mean, and what their list is called
 */

/** @typedef {ReturnType<typeof fieldCommands>} FieldCommands */

const SIGN = '/';

/** @type {typeof import('./text-at.js').nameAt} */
const commandAt = (value, caret) => (value.startsWith(SIGN) && caret > 0 ? { at: 0, typed: value.slice(SIGN.length, caret) } : null);

export function fieldCommands() {
  /** @type {import('./offers.js').Offers<FieldActions>} */
  const offers = createOffers();
  const names = namesTyped(SIGN, commandAt);
  /** Where something was typed last. @type {{ field: Typed, value: string, caret: number } | null} */
  let written = null;
  let changed = () => {};
  return {
    /** @param {() => readonly FieldActions[]} actions @returns {() => void} takes them back */
    offer(actions) {
      const leave = offers.offer(actions);
      changed();
      return leave;
    },

    /** @param {Pick<import('./field-offer.js').OfferDesk, 'renew'>} desk */
    source({ renew }) {
      changed = renew;
      return {
        /** @param {Typed} field @param {string | null} data */
        typed(field, data) {
          written = { field, value: field.value, caret: field.selectionStart };
          if (data?.endsWith(SIGN)) {
            names.begun(field);
          }
        },

        look() {},

        /** @param {Typed} field @returns {import('./field-offer.js').Offer | null} */
        offered(field) {
          const isWritten = written?.field === field && written.value === field.value && written.caret === field.selectionStart;
          const name = isWritten ? names.of(field) : null;
          const actions = name === null ? undefined : offers.all().find((one) => one.field === field);
          if (name === null || actions === undefined) {
            return null;
          }
          const { label, rows } = actions.offered(name.typed);
          return rows.length === 0 ? null : { ...name, label, rows, line: '', waits: false };
        },

        putAway: names.putAway,

        seenAgain: () => false,
      };
    },
  };
}
