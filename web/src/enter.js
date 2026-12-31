// @ts-check
/** The script of the page that signs a browser in with a link. */

import { enterDesk } from './enter-desk.js';
import { EnterView } from './enter-view.js';
import { source } from './enter-words.js';
import { takeSecret } from './link-secret.js';
import { h, render } from './preact.js';
import { changesDoor } from './server-door.js';
import { forgetPerson, keepsWordsOf, noteReplaced } from './sign-out.js';
import { required } from './view-config.js';

const page = document.getElementById('main');
const root = page?.querySelector('[data-enter]');
if (!page || !root) {
  throw new Error('the page that signs in has no place to draw in');
}
const next = required(page.dataset, 'next');
const tab = () => window.sessionStorage;
const desk = enterDesk({
  ticket: takeSecret(window),
  by: source(required(page.dataset, 'by'), 'data-by'),
  isPlain: window.location.protocol === 'http:',
  send: changesDoor({ base: '/ui/api', token: required(page.dataset, 'formToken') }).send,
  note: (member) => noteReplaced(tab, member),
  forget: (member) => forgetPerson(tab, member),
  // Nobody comes back to a link that is used up.
  leave: () => window.location.replace(next),
  onChange: () => draw(),
});
const view = { desk, next, keepsWords: (/** @type {string} */ member) => keepsWordsOf(tab, member) };
const draw = () => render(h(EnterView, view), root);
draw();
desk.look().catch((error) => console.error('yw: the link could not be read', error));
