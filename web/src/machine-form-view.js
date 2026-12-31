// @ts-check
/**
 * What the forms that change a file of a machine look like, whatever they change: the wait for the
 * machine, why it told nothing, the form with its two buttons, and why that was not saved.
 */

import { SendButton } from './connection-view.js';
import { isFocusLost } from './focus-lost.js';
import { ToRun } from './kanban-claim-agents.js';
import { Lock, Refusal } from './kanban-form-sending.js';
import { isLocked } from './machine-form-desk.js';
import { idAt } from './machine-setup-fields.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */
/** @typedef {import('./machine-form-desk.js').Unheard} Unheard */

/** Why there is nothing to change, and what a person does about it. @typedef {{ words: string, remedy: import('./kanban-start.js').Remedy | null }} Obstacle */

/** The command that brings a machine the newest yw. */
export const UPDATE = 'yw self-update';

/**
 * What is said of a machine that tells nothing.
 * @param {string} command the one that has it listen for this form
 * @returns {Readonly<Record<Unheard, Obstacle>>}
 */
export const unheardWhile = (command) => Object.freeze({
  nobody: { words: tr('No checkout listens there now.'), remedy: { words: tr('To have it listen, run in it:'), command } },
  old: tooOldFor(command),
  silent: { words: tr('The machine did not answer within a minute.'), remedy: null },
  failed: { words: tr('No answer came through the server.'), remedy: null },
});

/** What is said of a yw that does not know what it is asked. @param {string} command the one it is started with again @returns {Obstacle} */
export const tooOldFor = (command) => ({
  words: tr('The yw that listens there is too old to change this from here.'),
  remedy: { words: tr('Update it on the machine, then start {command} again:', { command }), command: UPDATE },
});

/** Why no run can start in a checkout, so that nothing of its file is changed here either. @type {Readonly<Record<'no_file' | 'unusable', Obstacle>>} */
export const WITHOUT_FILE = Object.freeze({
  no_file: { words: tr('This checkout has no .git/yw/run.toml, so no run can start in it. “Look at the project…” makes one.'), remedy: null },
  unusable: {
    words: tr('What .git/yw/run.toml says there cannot be used, so it is put right on the machine first.'),
    remedy: { words: tr('This says what is wrong with it:'), command: 'yw run preflight' },
  },
});

/** @param {{ obstacle: Obstacle }} props */
export const Told = ({ obstacle: { words, remedy } }) => [words, h(ToRun, { remedy })];

/** What is said while a form is on its way. */
const BUSY = Object.freeze({
  saving: tr('Saving on the machine…'),
  looking: tr('The machine did not answer. Looking whether it saved this…'),
});

/** What a form is refused for that each kind of form says alike. @typedef {{ is: 'linked' | 'not_written' }} OfFile */

/**
 * Why a form was not saved, as it is said by its buttons.
 * @param {{
 *   unsaved: import('./machine-form-desk.js').Unsaved<string, OfFile>,
 *   isShown: boolean,
 *   obstacle: Obstacle | null,
 *   command: string,
 * }} props `isShown` is whether a refused field is there to say the reason itself, `obstacle` why the machine
 *   did not say what came of the change, and `command` the one that listens there
 */
export const NotSaved = ({ unsaved, isShown, obstacle, command }) => {
  switch (unsaved.is) {
    case 'field':
      return h(Refusal, { why: isShown ? tr('Not saved. One field cannot be so, and says why.') : tr('Not saved: {why}.', { why: unsaved.why.replace(/\.$/, '') }) });
    case 'moved':
      return h(Refusal, { why: tr('Not saved. The file changed after you opened it. What it says now stands beside what you typed: look it over, then save again.') });
    case 'rest_in_file':
      return h(Refusal, { why: tr('Not saved. The file changed after you opened it. What still differs stands beside what you typed, and this form cannot change it. Look it over, then press Cancel.') });
    case 'lost':
      return h(Refusal, { why: tr('Not saved. The machine did not get the change. Save again.') });
    case 'linked':
      return h(Refusal, { why: tr('Not saved. The file there is a link, and yw does not write through one. Change it on the machine.') });
    case 'not_written':
      return h(Refusal, { why: tr('Not saved. The machine could not make the change. The terminal of {command} says why.', { command }) });
    case 'said':
      return h(Refusal, { why: unsaved.why });
    default:
      break;
  }
  const isUnknown = unsaved.is === 'unknown';
  return h(
    'div',
    { role: 'alert' },
    h(
      'p',
      { class: 'form-error' },
      isUnknown ? tr('It is not known whether this was saved.') : tr('Not saved.'),
      ' ',
      obstacle === null ? null : h(Told, { obstacle }),
    ),
    isUnknown ? h('p', { class: 'form-error' }, tr('What you typed stays here, and can be changed once that is known.')) : null,
  );
};

/**
 * A form that is open for a machine.
 * @param {{
 *   id: string,
 *   label: string,
 *   says: string,
 *   card: { busy: 'saving' | 'looking' | null, unsaved: { is: string } | null },
 *   refused: { place: string } | null,
 *   isNewToOlder: boolean,
 *   why: Children,
 *   instead?: { words: string, act: () => void } | null,
 *   children: Children,
 *   save: () => Promise<void>,
 *   close: () => void,
 * }} props `refused` is the field that cannot be so, `isNewToOlder` whether an older yw could not read the
 *   file once this is saved, `why` says why it was not saved, and `instead` is what can be done in place of
 *   saving
 */
export function MachineForm({ id, label, says, card, refused, isNewToOlder, why, instead = null, children, save, close }) {
  const { busy, unsaved } = card;
  const isUnknown = unsaved?.is === 'unknown';
  const element = useRef(/** @type {HTMLFormElement | null} */ (null));
  const goesOn = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const from = useRef(/** @type {Element | null} */ (null));
  useLayoutEffect(() => {
    const first = element.current?.querySelector(':is(select, input, textarea, button):enabled');
    if (isFocusLost() && first instanceof HTMLElement) {
      first.focus();
    }
  }, []);
  // What had the focus is locked while the form is on its way: it goes on in the field that was refused or
  // at the button that looks again, or comes back. A field can be gone by then, with its row or profile.
  useLayoutEffect(() => {
    if (busy !== null) {
      return;
    }
    const field = refused === null ? null : document.getElementById(idAt({ id }, refused.place));
    if (field !== null) {
      // Nothing in a folded profile takes the focus.
      const folded = field.closest('details');
      if (folded !== null) {
        folded.open = true;
      }
      field.focus();
    } else if (isFocusLost()) {
      const back = from.current;
      const isThere = back instanceof HTMLElement && back.isConnected;
      (isThere && !isUnknown ? back : goesOn.current)?.focus();
    }
    from.current = null;
  }, [busy, unsaved]);

  /** Does what sends the form, and keeps where the focus was. @param {() => void} send */
  const sends = (send) => {
    from.current = document.activeElement;
    send();
  };
  /** @param {SubmitEvent} event */
  const onSubmit = (event) => {
    event.preventDefault();
    if (instead === null) {
      sends(() => {
        save().catch((error) => console.error('yw: a form could not be saved on a machine', error));
      });
    }
  };
  const act = instead === null
    ? h(SendButton, { key: 'save', type: 'submit', class: 'btn btn--pri', ref: goesOn, disabled: busy !== null }, isUnknown ? tr('Look again') : tr('Save'))
    : h(SendButton, { key: 'instead', type: 'button', class: 'btn btn--pri', ref: goesOn, onClick: () => sends(instead.act) }, instead.words);
  return h(
    'form',
    { class: 'setup', ref: element, onSubmit, 'aria-label': label, noValidate: true },
    h('p', { class: 'hint' }, says),
    h(Lock, { busy: isLocked(card), children }),
    h(
      'div',
      { class: 'setup__end' },
      h('p', { class: 'form-stops', role: 'status' }, busy === null && isNewToOlder
        ? tr('A yw older than this one cannot read such a file and starts no run with it. Update every yw that works in this checkout first.')
        : busy === null ? null : BUSY[busy]),
      why ?? h(Refusal, { why: '' }),
      h(
        'div',
        { class: 'acts' },
        act,
        h('button', { type: 'button', class: 'btn', disabled: busy !== null, onClick: close }, tr('Cancel')),
      ),
    ),
  );
}

/**
 * What is said of a machine in place of its form.
 * @param {{ kind: string, obstacle: Obstacle | null, waits: string, again: (() => Promise<void>) | null, close: () => void }} props
 *   `kind` is what the card is at, `obstacle` why there is no form, `null` while the machine is asked, which
 *   `waits` says, and `again` asks it once more, where that can help
 */
export function NoForm({ kind, obstacle, waits, again, close }) {
  const first = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const asks = obstacle === null ? null : again;
  // The button that had the focus is gone with what it stood in.
  useLayoutEffect(() => {
    if (isFocusLost()) {
      first.current?.focus();
    }
  }, [kind]);
  return h(
    'div',
    { class: 'setup' },
    h('p', { role: 'status' }, obstacle === null ? waits : h(Told, { obstacle })),
    h(
      'div',
      { class: 'acts' },
      asks === null ? null : h('button', {
        type: 'button',
        class: 'btn btn--small',
        ref: first,
        key: 'again',
        onClick: () => {
          asks().catch((error) => console.error('yw: a machine could not be asked again', error));
        },
      }, tr('Ask again')),
      h('button', { type: 'button', class: 'btn btn--small', ref: asks === null ? first : undefined, key: 'close', onClick: close }, tr('Close')),
    ),
  );
}
