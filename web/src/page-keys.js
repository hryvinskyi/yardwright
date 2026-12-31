// @ts-check
/**
 * The keys every page has: `g` and a letter go to a screen, `?` shows the keys. The letters are those
 * the navigation's links carry. They are heard before those of the screen, whose own letters can be the
 * second one.
 */

import { keyName } from './key-name.js';
import { LEAD, isHeld, pressed } from './key-sequence.js';
import { isTaken } from './key-taken.js';
import { tr } from './translate.js';
import { required } from './view-config.js';

/**
 * The screens a letter leads to, as the navigation has them.
 * @param {ParentNode} scope
 * @throws {import('./shape.js').ContractError} when a link lacks its letter or its name
 */
export const goLinks = (scope) => Array.from(scope.querySelectorAll('a[data-go]'))
  .flatMap((link) => (link instanceof HTMLAnchorElement
    ? [{ href: link.href, letter: required(link.dataset, 'go'), name: required(link.dataset, 'goName') }]
    : []));

/**
 * @param {HTMLElement} app the `.app` element
 * @param {object} deps
 * @param {Pick<import('./offers.js').Offers<import('./key-help-view.js').KeyGroup>, 'offer'>} deps.help
 * @param {string} deps.commandKey the name of the key held for a command on this keyboard
 * @param {() => import('./send-key.js').SendsWith} deps.sendsWith
 * @param {() => void} deps.showHelp
 * @param {(href: string) => void} deps.open
 * @returns {void}
 */
export function mountPageKeys(app, { help, commandKey, sendsWith, showHelp, open }) {
  const doc = app.ownerDocument;
  /** @type {number | null} */
  let ledAt = null;

  help.offer(() => [
    {
      title: tr('Everywhere'),
      rows: [
        { keys: ['/', `${commandKey} K`], words: tr('Search, or do something') },
        { keys: ['@'], words: tr('Insert a saved text, in a field of several lines') },
        { keys: ['?'], words: tr('Show these keys') },
      ],
    },
    ...(doc.querySelector('[data-sends]') === null ? [] : [{
      title: tr('While you write'),
      rows: [
        { keys: [...(sendsWith() === 'plain' ? ['Enter'] : []), `${commandKey} Enter`], words: tr('Send a comment, an answer or a message') },
        ...(doc.querySelector('[data-formats]') === null ? [] : [
          { keys: [`${commandKey} B`], words: tr('Bold') },
          { keys: [`${commandKey} I`], words: tr('Italic') },
        ]),
        ...(doc.querySelector('[data-actions]') === null ? [] : [
          { keys: ['/'], words: tr('Choose what to do with the run, at the beginning of your words to an agent') },
        ]),
      ],
    }]),
    { title: tr('Go to'), rows: goLinks(app).map(({ letter, name }) => ({ keys: [LEAD, letter], words: name })) },
  ]);

  doc.addEventListener('keydown', (event) => {
    // A key held for another one is pressed before it, so it alone takes nothing back.
    if (!isHeld(event.key) && isTaken(event, doc)) {
      ledAt = null;
      return;
    }
    const key = keyName(event);
    const step = pressed(ledAt, key, event.timeStamp);
    ({ ledAt } = step);
    if (step.letter === null && key !== '?') {
      return;
    }
    // The second key is no key of the screen, also when it leads nowhere.
    event.preventDefault();
    if (step.letter === null) {
      showHelp();
      return;
    }
    const to = goLinks(app).find(({ letter }) => letter === step.letter);
    if (to !== undefined) {
      open(to.href);
    }
  }, { capture: true });
}
