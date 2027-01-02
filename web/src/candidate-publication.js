// @ts-check
/**
 * The publication of the proposal that the page shows, put together: the button beside its command, and the question
 * that a press on it asks. The question is drawn by whoever holds this, where nothing replaces it.
 */

import { publishPlace } from './candidate-publish-place.js';
import { PublishFirst, PublishHere } from './candidate-publish-view.js';
import { publishingOf } from './candidate-publishing.js';
import { connected } from './connection-view.js';
import { h } from './preact.js';

/**
 * @param {HTMLElement} app the `.app` element
 * @param {object} deps
 * @param {import('./page-connection.js').PageConnection} deps.connection
 * @param {Pick<ReturnType<typeof import('./candidate-desk.js').candidateDesk>, 'state' | 'press' | 'about'>} deps.desk
 * @param {() => void} deps.onChange
 */
export function candidatePublication(app, { connection, desk, onChange }) {
  const here = publishPlace(app);
  /** The proposal that the person is asked about. @type {number | null} */
  let asked = null;
  /** Whether the question closed since the button was drawn last. */
  let hasClosed = false;

  const publishing = () => {
    const publishable = here.shown();
    const state = desk.state();
    return publishable === null || state.closed !== null ? null : publishingOf(state, publishable);
  };

  const press = () => {
    asked = here.shown()?.proposal ?? null;
    onChange();
  };

  const close = () => {
    hasClosed ||= asked !== null;
    asked = null;
  };

  /** @param {string} place */
  const agree = (place) => {
    const publishable = here.shown();
    if (asked === null || publishable === null) {
      return;
    }
    close();
    desk.press(place, { id: publishable.candidate, scenario: publishable.name }, { do: 'publish', proposal: publishable.proposal });
  };

  return {
    /** The page may have another proposal now. */
    find() {
      here.find();
      desk.about(here.shown()?.candidate ?? null);
      onChange();
    },

    /** The question, while the person is asked and it can still be published. */
    question() {
      const publishable = here.shown();
      const now = publishing();
      if (asked === null || now === null || now.offers.length === 0 || publishable?.proposal !== asked) {
        close();
        return null;
      }
      return h(PublishFirst, {
        key: 'publish',
        publishable,
        publishing: now,
        agree,
        leave: () => {
          close();
          onChange();
        },
      });
    },

    /** Draws the button and what stands at it. */
    draw() {
      const now = publishing();
      const isNothing = now === null || (now.says.length === 0 && now.offers.length === 0);
      here.draw(isNothing ? null : connected(connection, h(PublishHere, { publishing: now, press })), hasClosed);
      hasClosed = false;
    },

    leave: here.leave,
  };
}
