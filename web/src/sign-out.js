// @ts-check
/**
 * What a tab forgets when its person signs out: the words they typed and did not send. It forgets them
 * once they are signed out, not when they ask for it: a sign-out that is refused, or gets no answer,
 * takes nothing away. Neither does a session that ends by itself, since the person signs in again and
 * goes on. Whoever goes on as somebody else in the same browser signs them out as well. The answer to that
 * can be lost, so it is noted before it is asked for, and the next page that is drawn for somebody else
 * forgets them.
 */

import { ofPerson, peopleWith, tabKeep } from './tab-keep.js';
import { required } from './view-config.js';

/** The name under which the tab keeps that its person asked to sign out. */
const ASKED = 'yw.sign-out';

/** The name under which the tab keeps that somebody else signs in in the place of its person. */
const REPLACED = 'yw.sign-over';

/** @typedef {() => import('./tab-keep.js').Store} OpenStore throws where the browser refuses the page to keep anything */

/** What the tab keeps for a person. @param {OpenStore} store @param {string} person */
const keptFor = (store, person) => tabKeep(() => ofPerson(store(), person));

/**
 * Whether the tab keeps something that this person typed and did not send.
 * @param {OpenStore} store
 * @param {string} person
 */
export const keepsWordsOf = (store, person) => keptFor(store, person).named('').some((name) => name !== ASKED && name !== REPLACED);

/**
 * Forgets all that the tab keeps for a person, that they are being signed out as well.
 * @param {OpenStore} store
 * @param {string} person
 * @returns {void}
 */
export function forgetPerson(store, person) {
  const kept = keptFor(store, person);
  kept.named('').forEach((name) => kept.write(name, null));
}

/** Forgets everybody of whom the tab keeps this note. @param {OpenStore} store @param {string} note */
const forgetNoted = (store, note) => peopleWith(store, note).forEach((person) => forgetPerson(store, person));

/**
 * Notes in the tab that somebody else signs in in the place of `person`, before the server is asked for that.
 * @param {OpenStore} store
 * @param {string} person
 * @returns {void}
 */
export const noteReplaced = (store, person) => keptFor(store, person).write(REPLACED, '1');

/**
 * Settles the notes of before on a page that is drawn for `person`. Such a page never answers a sign-out that
 * was made: whoever asked for one was refused or got no answer, and keeps what they typed. In whose place
 * somebody else signed in is forgotten, unless they are the one who is signed in after all.
 * @param {OpenStore} store
 * @param {string} person
 * @returns {void}
 */
export function settleSignOuts(store, person) {
  peopleWith(store, ASKED).forEach((asked) => keptFor(store, asked).write(ASKED, null));
  keptFor(store, person).write(REPLACED, null);
  forgetNoted(store, REPLACED);
}

/**
 * Has the form that signs a person out (`form[data-sign-out]`, which names them) note in the tab who asked for
 * it, also a form drawn later.
 * @param {Document} doc
 * @param {OpenStore} store
 * @returns {void}
 */
export function mountSignOut(doc, store) {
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
export const forgetSignedOut = (store) => forgetNoted(store, ASKED);
