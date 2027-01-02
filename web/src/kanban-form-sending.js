// @ts-check
/**
 * Sending a form: how a request of the board goes, and, for the forms of every page, the lock of the fields
 * meanwhile and the words of a refusal. A form reads its fields when it is sent and shows why it was refused above its buttons.
 */

import { filledWith } from './kanban-filled.js';
import { SESSION_ENDED } from './kanban-outcomes.js';
import { SignIn } from './kanban-parts.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-requests.js').Ask} Ask */
/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-filled.js').Entries} Entries */

/**
 * What a form is given besides its fields.
 * @typedef {object} Sending
 * @property {import('./kanban-store.js').Kanban} kanban
 * @property {Ask} ask
 * @property {import('./kanban-requests.js').Subject | null} subject
 * @property {string} [pick] what was picked with the request
 */

/** @type {readonly import('./kanban-requests.js').Similar[]} */
const NONE = [];

/** @type {readonly string[]} */
const NONE_LACKING = [];

/**
 * Whether the focus is in a form, or only on what the form stands in: its dialog, which takes a press on
 * no field, or the page.
 * @param {HTMLFormElement | null} form
 */
function holdsFocus(form) {
  const { activeElement: at, body } = document;
  return at === body || (at !== null && form !== null && (form.contains(at) || at.contains(form)));
}

/**
 * Sending a form: whether its request is on its way, why it was refused, and what it was asked to
 * answer about. All of it is the request's, so a form opened again while it is on its way shows how
 * it ends; of a refusal from before the form was opened only the items to answer about are shown. A
 * request on its way is not sent again. When the form that sent it is gone by then, the board says
 * why it was refused.
 *
 * A form that is opened while its request is on its way and kept nothing of what was sent waits for
 * the answer: its fields would show something else than what was sent.
 *
 * Of words that were left in the form before it was opened, `left` says how they stand until the form is
 * sent, by what `onTyped` tells of what the person goes on typing. The form is drawn anew after each
 * `input` then, before the browser tells of the `change`: a control whose value the form keeps listens
 * to `input`, or it is set back to what it was.
 *
 * `lacking` are the files the last sending named that nobody has any more: the form is to do without them.
 * `field` is the one the refusal is about, by its name in the request, where the server names one.
 *
 * The focus of the fields goes while they are locked, and comes back with them unless the person
 * moved it elsewhere.
 * @param {Sending} sending
 * @param {(focused: boolean) => void} [onDone] what the form does once its request is made, given
 *   whether the focus is its own
 */
export function useSending({ kanban, ask, subject, pick }, onDone = () => {}) {
  const id = subject?.id ?? null;
  const { sending, refusal, done } = kanban.progress(ask, id, pick);
  const [earlier] = useState(refusal);
  const [found] = useState(() => ({ any: kanban.left(ask, id, pick) !== '', done }));
  const [typed, setTyped] = useState(0);
  const similar = refusal?.similar ?? NONE;
  const shown = sending || refusal === earlier ? null : refusal;
  const sent = useRef(/** @type {{ form: HTMLFormElement, focus: Element | null } | null} */ (null));
  const seen = useRef(done);
  const stands = useRef(true);
  const waits = useRef(sending && kanban.draft(ask, id, pick).length === 0);
  waits.current &&= sending;
  useLayoutEffect(() => () => {
    stands.current = false;
  }, []);
  useLayoutEffect(() => {
    if (sending) {
      return;
    }
    const { form = null, focus = null } = sent.current ?? {};
    sent.current = null;
    if (seen.current !== done) {
      seen.current = done;
      onDone(holdsFocus(form));
    } else if (focus instanceof HTMLElement && holdsFocus(form)) {
      focus.focus();
    }
  }, [sending, done]);

  /** @param {SubmitEvent} event */
  const onSubmit = (event) => {
    event.preventDefault();
    const { currentTarget: form } = event;
    if (kanban.progress(ask, id, pick).sending || !(form instanceof HTMLFormElement)) {
      return;
    }
    const { activeElement } = document;
    sent.current = { form, focus: form.contains(activeElement) ? activeElement : null };
    kanban.send(ask, subject, filledWith(entriesOf(form)), similar, pick).then(
      (answer) => {
        if (answer.kind === 'refused' && !stands.current) {
          kanban.say(subject === null ? answer.why : `${subject.label}: ${answer.why}`);
        }
      },
      (error) => console.error('yw: a form could not be sent', error),
    );
  };
  return {
    busy: sending,
    waits: waits.current,
    why: shown?.why ?? '',
    field: shown?.field ?? null,
    left: !found.any || sending || refusal !== earlier || done !== found.done ? '' : kanban.left(ask, id, pick, typed > 0),
    onTyped: () => setTyped((times) => times + 1),
    similar,
    lacking: refusal?.lacking ?? NONE_LACKING,
    onSubmit,
  };
}

/** Whether a request like this one is on its way. @param {Sending} sending */
export const isOnItsWay = ({ kanban, ask, subject, pick }) => kanban.progress(ask, subject?.id ?? null, pick).sending;

/**
 * Sends a request that needs no form, unless one like it is on its way; the board says why it was
 * refused.
 * @param {Sending} sending
 * @param {Entries} [entries] what is sent with it
 */
export function sendAtOnce(sending, entries = []) {
  if (isOnItsWay(sending)) {
    return;
  }
  const { kanban, ask, subject, pick } = sending;
  kanban.send(ask, subject, filledWith(entries), NONE, pick).then(
    (answer) => {
      if (answer.kind === 'refused') {
        kanban.say(answer.why);
      }
    },
    (error) => console.error('yw: a request could not be sent', error),
  );
}

/**
 * What a button needs whose press sends a request at once: while one like it is on its way the button
 * says that it takes no press, and keeps the focus.
 * @param {Sending} sending
 * @param {Entries} [entries] what is sent with it
 */
export const pressSends = (sending, entries) => ({
  'aria-disabled': isOnItsWay(sending) ? /** @type {const} */ ('true') : undefined,
  onClick: () => sendAtOnce(sending, entries),
});

/**
 * The fields of a form. They are locked while its request is on its way, so nothing is typed that
 * would be neither sent nor kept; a form that waits for the answer says so in their place.
 * @param {{ busy: boolean, waits?: boolean, children: Children }} props
 */
export const Lock = ({ busy, waits = false, children }) => (waits
  ? h('p', { class: 'dim' }, tr('A request like this is on its way already. Waiting for the answer.'))
  : h('fieldset', { class: 'lock', role: 'presentation', disabled: busy }, children));

/**
 * The fields of a form, as names and values; a file is no field of these forms.
 * @param {HTMLFormElement} form
 * @returns {Entries}
 */
export const entriesOf = (form) => Array.from(new FormData(form).entries()).flatMap(([name, value]) =>
  (typeof value === 'string' ? [/** @type {const} */ ([name, value])] : []));

/** How the words stand that were left in a form. @param {{ words: string }} props */
export const Left = ({ words }) => (words === '' ? null : h('p', { class: 'hint' }, words));

/**
 * Why a form was refused. Where the session ended the way to sign in is there too: a form that lies over
 * the page keeps a person from the page's own.
 * @param {{ why: string }} props
 */
export const Refusal = ({ why }) => h('div', { role: 'alert' }, why === '' ? null : h(
  'p',
  { class: 'form-error' },
  why,
  why === SESSION_ENDED ? [' ', h(SignIn, { key: 'sign-in' })] : null,
));
