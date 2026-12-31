// @ts-check
/**
 * The strip above the work (`[data-connection]`) that says how the page stands with the server while it
 * does not follow the work, and offers to read it again where the server answers. What the person asked for
 * and did not get is said there too, in front: the words change, so whoever does not see them hears them.
 * The strip is on the page before it says anything, or its first words would be heard by nobody.
 */

import { READ_AGAIN, connectionWords } from './connection-words.js';
import { tr } from './translate.js';

/** Said of a request without an answer while the page does not know yet whether the server is there. */
const SILENT = tr('The server did not answer. Try again.');

/**
 * Keeps the strip of `doc` as the connection stands.
 * @param {Document} doc
 * @param {Pick<import('./page-connection.js').PageConnection, 'standing' | 'subscribe' | 'again'>} connection
 * @param {{ now(): Date }} clock
 * @returns {{ missed: (what: string) => void, settle: () => void }} `missed` says what did not come of what the
 *   person asked for, until the connection changes or `settle` takes it back
 */
export function mountConnectionStrip(doc, connection, clock) {
  const strip = doc.querySelector('[data-connection]');
  const app = doc.querySelector('.app');
  const banner = doc.createElement('div');
  banner.className = 'banner banner--warn banner--standing';
  const words = doc.createElement('p');
  words.className = 'banner__text';
  const again = doc.createElement('button');
  again.type = 'button';
  again.className = 'banner__action';
  again.textContent = READ_AGAIN;
  again.addEventListener('click', connection.again);

  /** @param {string} missed */
  const show = (missed) => {
    const standing = connection.standing();
    const { link } = standing;
    const stands = connectionWords(standing, clock.now());
    app?.setAttribute('data-link', link);
    words.textContent = missed === '' ? stands : `${missed} ${stands === '' ? SILENT : stands}`;
    const isLeft = doc.activeElement === again && link !== 'quiet';
    banner.replaceChildren(...(link === 'quiet' ? [words, again] : [words]));
    strip?.replaceChildren(...(words.textContent === '' ? [] : [banner]));
    if (isLeft && strip instanceof HTMLElement) {
      strip.focus();
    }
  };
  const settle = () => show('');
  connection.subscribe(settle);
  return { missed: show, settle };
}
