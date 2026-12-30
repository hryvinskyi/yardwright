// @ts-check
/**
 * A live conversation: messages posted to it are appended as they arrive, an acknowledgement marks
 * its recipient in the message's list, and a pill counts the messages appended and links to the first.
 * When the log no longer reaches back to what the page shows, the page loads again from the address it is
 * read from, unless a reply is being written. What each message and acknowledgement shows is decided by
 * `message-view.js`, built by `message-elements.js`, and later replaced by its rendered form by
 * `message-rerender.js`; times are written against the clock given.
 *
 * The conversation starts from the cursor its markup was rendered at (`data-after`): every event
 * after it is applied once, those the page's stream delivered before the conversation was mounted
 * as well as those it delivers later, and a message the page already shows is not appended again.
 * Whenever the page is read again, as after the stream was away, the conversation takes from the answer
 * what it missed.
 */

import { ackOf, messageOf } from './events.js';
import { anchorOf } from './message-anchors.js';
import { buildMessage, showAck } from './message-elements.js';
import { forPage, renderedMessages } from './message-rendering.js';
import { createRerender } from './message-rerender.js';
import { ackEntryView, messageView } from './message-view.js';
import { trCount } from './translate.js';
import { parseThreadConfig } from './view-config.js';

/**
 * What a conversation is given.
 * @typedef {object} ThreadDeps
 * @property {{ now(): Date }} clock the time the conversation's times are written against
 * @property {import('./stream-catch-up.js').SubscribeAfter} subscribe the screen's stream, from a cursor on
 * @property {import('./region-answer.js').FetchRegions} fetchRegions reads the conversation's page
 *   again for the rendered form of the messages appended live
 * @property {import('./readable-address.js').PageAddress} address the address the page is read from
 *   again
 */

/**
 * A conversation on the page.
 * @typedef {object} Conversation
 * @property {(region: Element) => void} catchUp takes from the conversation's region, as the server renders
 *   it now, the messages and the acknowledgements that the page lacks
 * @property {() => void} teardown
 */

/** What is mounted where there is nothing to keep live. @type {Conversation} */
const NOTHING = Object.freeze({ catchUp: () => {}, teardown: () => {} });

/** @type {WeakSet<HTMLElement>} */
const mounted = new WeakSet();

/**
 * @template {Element} T
 * @param {ParentNode} root
 * @param {string} selector
 * @param {new (...args: never[]) => T} type
 * @returns {T | null}
 */
function find(root, selector, type) {
  const found = root.querySelector(selector);
  return found instanceof type ? found : null;
}

/** Who acknowledged a message: whoever is waited for has no time yet. @param {Element} message */
const acknowledgedBy = (message) => Array.from(message.querySelectorAll('[data-ack-member]'))
  .filter((entry) => entry.querySelector('time') !== null)
  .map((entry) => entry.getAttribute('data-ack-member'));

/**
 * Whether an answer names somebody who acknowledged a message and whom the page does not. The other way round
 * the stream was faster than the answer.
 * @param {Element} rendered
 * @param {Element} shown
 */
function tellsMore(rendered, shown) {
  const known = new Set(acknowledgedBy(shown));
  return acknowledgedBy(rendered).some((member) => !known.has(member));
}

/**
 * Writes into a message who acknowledged it by now. The rest of it stays as it is, with the focus in it.
 * @param {Element} shown
 * @param {Element} next the message as it is by now
 */
function takeAcks(shown, next) {
  const acks = next.querySelector('[data-ack-list]');
  if (acks !== null) {
    shown.querySelector('[data-ack-list]')?.replaceWith(acks);
  }
  if (next.querySelector('form[data-ack-form]') === null) {
    shown.querySelectorAll('form[data-ack-form]').forEach((form) => form.remove());
  }
}

/**
 * Mounts the live behaviour on a conversation's root. Mounting the same element again does nothing.
 * @param {HTMLElement} root the element carrying `data-thread-view`
 * @param {ThreadDeps} deps
 * @returns {Conversation}
 */
export function mount(root, deps) {
  if (mounted.has(root)) {
    return NOTHING;
  }
  let config;
  try {
    config = parseThreadConfig(root.dataset);
  } catch (error) {
    console.error('yw: the thread page is missing its configuration', error);
    return NOTHING;
  }
  const list = find(root, '[data-messages]', HTMLElement);
  const template = find(root, 'template[data-message-template]', HTMLTemplateElement);
  const ackTemplate = find(root, 'template[data-ack-done-template]', HTMLTemplateElement);
  const pill = find(root, '[data-live-pill]', HTMLAnchorElement);
  const pillText = find(root, '[data-live-pill-text]', HTMLElement);
  if (
    list === null ||
    template === null ||
    ackTemplate === null ||
    pill === null ||
    pillText === null
  ) {
    console.error('yw: the thread page is missing a part the live view needs');
    return NOTHING;
  }
  mounted.add(root);
  const controller = new AbortController();
  const { signal } = controller;
  const { clock, subscribe, fetchRegions, address } = deps;
  const thread = config.thread;
  const doc = root.ownerDocument;
  const rerender = createRerender({ root, signal, clock, fetchRegions, address });
  let fresh = 0;

  /** Counts a message that came while the page was open. @param {string} anchor */
  const count = (anchor) => {
    fresh += 1;
    if (fresh === 1) {
      pill.href = `#${anchor}`;
    }
    pillText.textContent = trCount('1 new message', '{count} new messages', fresh);
    pill.hidden = false;
  };

  /** @param {import('./events.js').StreamMessage} message */
  const append = (message) => {
    const view = messageView(message, config, clock.now());
    if (doc.getElementById(view.anchor) !== null) {
      return;
    }
    const item = buildMessage(template, view);
    if (item === null) {
      return;
    }
    list.append(item);
    rerender.add(message.id);
    count(view.anchor);
  };

  pill.addEventListener('click', () => {
    pill.hidden = true;
    fresh = 0;
  }, { signal });

  /** @param {import('./events.js').StreamEvent} event */
  const onEvent = (event) => {
    const message = messageOf(event, thread);
    if (message !== null) {
      append(message);
    }
    const acked = ackOf(event, thread);
    if (acked !== null) {
      showAck(root, ackTemplate, acked.message, ackEntryView(acked, config.me, clock.now()));
    }
  };

  const onResync = () => {
    const draft = find(root, 'textarea[name="body"]', HTMLTextAreaElement);
    if (draft !== null && draft.value.trim() !== '') {
      return;
    }
    address.reload();
  };

  /** @param {Element} region */
  const catchUp = (region) => {
    if (find(region, '[data-thread-view]', HTMLElement)?.dataset.threadId !== root.dataset.threadId) {
      return;
    }
    /** The message shown above the one looked at. @type {Element | null} */
    let above = null;
    for (const [id, rendered] of renderedMessages(region)) {
      const anchor = anchorOf(id);
      const shown = doc.getElementById(anchor);
      if (shown !== null && !tellsMore(rendered, shown)) {
        above = shown;
        continue;
      }
      const next = forPage(doc, rendered, clock);
      if (shown !== null) {
        takeAcks(shown, next);
        above = shown;
      } else {
        list.insertBefore(next, above === null ? list.firstElementChild : above.nextElementSibling);
        count(anchor);
        above = next;
      }
    }
  };

  const unsubscribe = subscribe({ onEvent, onEnded: rerender.cancel, onResync }, config.after);

  return {
    catchUp,
    teardown: () => {
      unsubscribe();
      rerender.cancel();
      controller.abort();
      mounted.delete(root);
    },
  };
}
