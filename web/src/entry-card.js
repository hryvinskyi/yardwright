// @ts-check
/** What the cards of the pages that let somebody in share: the title, and the word of whoever is signed in. */

import { isFocusLost } from './focus-lost.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { tr, trWith } from './translate.js';

/** Whether the tab keeps words that a member typed in it and did not send. @typedef {(member: string) => boolean} KeepsWords */

/**
 * The title of the page's card. One that comes in place of what the person used takes the focus.
 * @param {{ isUsed: boolean, children: import('./preact.js').ComponentChildren }} props
 */
export function Title({ isUsed, children }) {
  const title = useRef(/** @type {HTMLHeadingElement | null} */ (null));
  useLayoutEffect(() => {
    if (isUsed && isFocusLost()) {
      title.current?.focus();
    }
  }, []);
  return h('h1', { tabIndex: -1, ref: title }, children);
}

/**
 * Whose session ends in this browser, with the box that says so.
 * @param {{ signedIn: import('./signed-in-here.js').SignedIn, losesWords: boolean }} props
 */
export const GivesUp = ({ signedIn: { handle, project }, losesWords }) => h(
  'div',
  { class: 'entry__held' },
  h(
    'p',
    {},
    trWith('In this browser {handle} of {project} is signed in.', { handle: h('b', {}, handle), project: h('b', {}, project) }),
    losesWords ? [' ', tr('What they typed in this tab and did not send is forgotten when they are signed out.')] : null,
  ),
  h('label', { class: 'check' }, h('input', { type: 'checkbox', name: 'agrees', value: 'yes', required: true }), tr('Sign {handle} out here', { handle })),
);
