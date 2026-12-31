// @ts-check
/** The script of the page that joins a project. */

import { joinDesk } from './join-desk.js';
import { JoinView } from './join-view.js';
import { takeSecret } from './link-secret.js';
import { newKeyOf } from './new-key.js';
import { h, render } from './preact.js';
import { copyingWith } from './secret-text.js';
import { changesDoor } from './server-door.js';
import { forgetPerson, keepsWordsOf, noteReplaced } from './sign-out.js';
import { required } from './view-config.js';

/** What a secret of yw begins with, the key of a page too. */
const MARK = 'yw_';

const page = document.getElementById('main');
const root = page?.querySelector('[data-join]');
if (!page || !root) {
  throw new Error('the page that joins has no place to draw in');
}
const tab = () => window.sessionStorage;
const desk = joinDesk({
  secret: takeSecret(window),
  key: `${MARK}${newKeyOf(window)()}`,
  send: changesDoor({ base: '/ui/api', token: required(page.dataset, 'formToken') }).send,
  note: (member) => noteReplaced(tab, member),
  forget: (member) => forgetPerson(tab, member),
  onChange: () => draw(),
});
const view = { desk, offersMail: page.dataset.offersMail !== undefined, copy: copyingWith(window.navigator.clipboard), keepsWords: (/** @type {string} */ member) => keepsWordsOf(tab, member) };
const draw = () => render(h(JoinView, view), root);
draw();
desk.look().catch((error) => console.error('yw: the invitation could not be read', error));
