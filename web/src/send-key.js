// @ts-check
/**
 * The key that sends what is typed. A field whose form is sent by a key carries `data-sends`, and so does
 * a part of the page that opens such fields. `Enter` with the command key or Control always sends it, and
 * `Enter` alone does when the person chose so in this browser: `Shift` and `Enter` make a new line then.
 * An `Enter` that ends the composing of a letter sends nothing, and one that is held down or pressed
 * again while the page waits for the answer sends nothing more.
 */

import { keptChoice } from './kept-choice.js';
import { isComposing } from './key-name.js';

/** Which `Enter` sends. @typedef {'command' | 'plain'} SendsWith */
/** @typedef {ReturnType<typeof sendKey>} SendKey */

/**
 * @param {Pick<KeyboardEvent, 'key' | 'keyCode' | 'metaKey' | 'ctrlKey' | 'shiftKey' | 'altKey' | 'isComposing'>} event
 * @param {SendsWith} choice
 * @returns {boolean}
 */
export function isSending(event, choice) {
  if (event.key !== 'Enter' || isComposing(event)) {
    return false;
  }
  return event.metaKey || event.ctrlKey || (choice === 'plain' && !event.shiftKey && !event.altKey);
}

/** @param {Window} win */
export function sendKey(win) {
  /** @type {import('./kept-choice.js').KeptChoice<SendsWith>} */
  const choice = keptChoice(win, 'yw.sends-with', ['command', 'plain']);

  /** The forms the browser is leaving the page with. @type {WeakSet<HTMLFormElement>} */
  let leaving = new WeakSet();

  win.document.addEventListener('keydown', (event) => {
    const { target } = event;
    if (event.defaultPrevented || !(target instanceof HTMLTextAreaElement) || !('sends' in target.dataset) || !isSending(event, choice.chosen())) {
      return;
    }
    event.preventDefault();
    if (!event.repeat && target.form !== null && !leaving.has(target.form)) {
      target.form.requestSubmit();
    }
  });
  // Heard after everything of the page that can keep the browser from sending a form itself.
  win.addEventListener('submit', (event) => {
    if (!event.defaultPrevented && event.target instanceof HTMLFormElement) {
      leaving.add(event.target);
    }
  });
  win.addEventListener('pageshow', () => {
    leaving = new WeakSet();
  });

  return choice;
}
