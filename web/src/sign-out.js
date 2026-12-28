// @ts-check
/**
 * What a tab forgets when its person signs out: the words they typed and did not send. It forgets them
 * once they are signed out, not when they ask for it: a sign-out that is refused, or gets no answer,
 * takes nothing away. Neither does a session that ends by itself, since the person signs in again and
 * goes on.
 */

import { ofPerson, peopleWith, tabKeep } from './tab-keep.js';
import { required } from './view-config.js';

/** The name under which the tab keeps that its person asked to sign out. */
const ASKED = 'yw.sign-out';

/**
 * What the tab keeps for each person who asked to sign out in it.
 * @param {() => import('./tab-keep.js').Store} store
 */
const ofLeaving = (store) => peopleWith(store, ASKED).map((person) => tabKeep(() => ofPerson(store(), person)));

/**
 * Has the form that signs a person out (`form[data-sign-out]`, which names them) note in the tab who
 * asked for it, also a form drawn later. A page with such a form never answers a sign-out that was made,
 * so it takes back the notes of before: whoever left one was refused or got no answer, and keeps what
 * they typed.
 * @param {Document} doc
 * @param {() => import('./tab-keep.js').Store} store throws where the browser refuses the page to keep
 *   anything
 * @returns {void}
 */
export function mountSignOut(doc, store) {
  ofLeaving(store).forEach((kept) => kept.write(ASKED, null));
  doc.addEventListener('submit', ({ target }) => {
    if (target instanceof HTMLFormElement && target.matches('[data-sign-out]')) {
      const person = required(target.dataset, 'signOut');
      tabKeep(() => ofPerson(store(), person)).write(ASKED, '1');
    }
  });
}

/**
 * Forgets all that the tab keeps for whoever asked to sign out in it, their asking too. For the page
 * that answers once they are signed out.
 * @param {() => import('./tab-keep.js').Store} store throws where the browser refuses the page to keep
 *   anything
 * @returns {void}
 */
export function forgetSignedOut(store) {
  ofLeaving(store).forEach((kept) => kept.named('').forEach((name) => kept.write(name, null)));
}
