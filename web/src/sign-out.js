// @ts-check
/**
 * What a tab forgets when its person signs out: the words they typed and did not send. It forgets them
 * once they are signed out, not when they ask for it: a sign-out that is refused, or gets no answer,
 * takes nothing away. Neither does a session that ends by itself, since the person signs in again and
 * goes on. Whoever goes on as somebody else in the same browser leaves as well.
 */

import { ofPerson, peopleWith, tabKeep } from './tab-keep.js';
import { required } from './view-config.js';

/** The name under which the tab keeps that its person asked to sign out. */
const ASKED = 'yw.sign-out';

/** @typedef {() => import('./tab-keep.js').Store} OpenStore throws where the browser refuses the page to keep anything */

/** What the tab keeps for a person. @param {OpenStore} store @param {string} person */
const keptFor = (store, person) => tabKeep(() => ofPerson(store(), person));

/**
 * Whether the tab keeps something that this person typed and did not send.
 * @param {OpenStore} store
 * @param {string} person
 */
export const keepsWordsOf = (store, person) => keptFor(store, person).named('').some((name) => name !== ASKED);

/**
 * Forgets all that the tab keeps for a person, that they asked to sign out as well.
 * @param {OpenStore} store
 * @param {string} person
 * @returns {void}
 */
export function forgetPerson(store, person) {
  const kept = keptFor(store, person);
  kept.named('').forEach((name) => kept.write(name, null));
}

/**
 * Has the form that signs a person out (`form[data-sign-out]`, which names them) note in the tab who
 * asked for it, also a form drawn later. A page with such a form never answers a sign-out that was made,
 * so it takes back the notes of before: whoever left one was refused or got no answer, and keeps what
 * they typed.
 * @param {Document} doc
 * @param {OpenStore} store
 * @returns {void}
 */
export function mountSignOut(doc, store) {
  peopleWith(store, ASKED).forEach((person) => keptFor(store, person).write(ASKED, null));
  doc.addEventListener('submit', ({ target }) => {
    if (target instanceof HTMLFormElement && target.matches('[data-sign-out]')) {
      keptFor(store, required(target.dataset, 'signOut')).write(ASKED, '1');
    }
  });
}

/**
 * Forgets all that the tab keeps for whoever asked to sign out in it, their asking too. For the page
 * that answers once they are signed out.
 * @param {OpenStore} store
 * @returns {void}
 */
export function forgetSignedOut(store) {
  peopleWith(store, ASKED).forEach((person) => forgetPerson(store, person));
}
