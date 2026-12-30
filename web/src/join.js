// @ts-check
/**
 * The script of the page that joins a project. The secret of the link leaves the address before anything
 * is asked for, so it is neither in the history of the browser nor in a picture of the page.
 */

import { joinDesk } from './join-desk.js';
import { secretIn } from './join-link.js';
import { JoinView } from './join-view.js';
import { newKeyOf } from './new-key.js';
import { h, render } from './preact.js';
import { copyingWith } from './secret-text.js';
import { changesDoor } from './server-door.js';
import { required } from './view-config.js';

/** What a secret of yw begins with, the key of a page too. */
const MARK = 'yw_';

const page = document.getElementById('main');
const root = page?.querySelector('[data-join]');
if (!page || !root) {
  throw new Error('the page that joins has no place to draw in');
}
const secret = secretIn(window.location.hash);
if (secret !== null) {
  window.history.replaceState(null, '', window.location.pathname);
}
const desk = joinDesk({
  secret,
  key: `${MARK}${newKeyOf(window)()}`,
  send: changesDoor({ base: '/ui/api', token: required(page.dataset, 'formToken') }).send,
  onChange: () => draw(),
});
const copy = copyingWith(window.navigator.clipboard);
const draw = () => render(h(JoinView, { desk, copy }), root);

// A link pasted into the address of this very page changes nothing but what stands behind its `#`, and
// loads nothing by itself.
window.addEventListener('hashchange', () => {
  if (secretIn(window.location.hash) !== null) {
    window.location.reload();
  }
});
draw();
desk.look().catch((error) => console.error('yw: the invitation could not be read', error));
