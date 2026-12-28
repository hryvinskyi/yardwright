// @ts-check
/**
 * What is open for a machine in the settings: the wait for its answer, why it told nothing, or the form
 * that changes how its runs work.
 */

import { isFocusLost } from './focus-lost.js';
import { ToRun } from './kanban-claim-agents.js';
import { LISTEN } from './kanban-control.js';
import { Lock, Refusal } from './kanban-form-sending.js';
import { Agents } from './machine-setup-agents.js';
import { isLocked } from './machine-setup-desk.js';
import { idAt } from './machine-setup-fields.js';
import { isNewToOlder, placesOf } from './machine-setup-form.js';
import { Branches, PullRequests, Steps } from './machine-setup-look.js';
import { fileSays } from './machine-setup-words.js';
import { h, useLayoutEffect, useRef } from './preact.js';

/** @typedef {import('./machine-setup-desk.js').SetupDesk} SetupDesk */
/** @typedef {import('./machine-setup-desk.js').Card} Card */
/** @typedef {import('./machine-setup-desk.js').Unsaved} Unsaved */
/** @typedef {import('./machine-setup-desk.js').Unheard} Unheard */
/** @typedef {import('./machine-setup.js').Closed} Closed */

/** Why there is nothing to change, and what a person does about it. @typedef {{ words: string, remedy: import('./kanban-start.js').Remedy | null }} Obstacle */

/** The command that brings a machine the newest yw. */
const UPDATE = 'yw self-update';

/** @type {Readonly<Record<Unheard, Obstacle>>} */
export const UNHEARD = Object.freeze({
  nobody: { words: 'No checkout listens there now.', remedy: { words: 'To have it listen, run in it:', command: LISTEN } },
  old: {
    words: 'The yw that listens there is too old to change this from here.',
    remedy: { words: `Update it on the machine, then start ${LISTEN} again:`, command: UPDATE },
  },
  silent: { words: 'The machine did not answer within a minute.', remedy: null },
  failed: { words: 'No answer came through the server.', remedy: null },
});

/** @type {Readonly<Record<Closed, Obstacle>>} */
const CLOSED = Object.freeze({
  no_file: { words: 'This checkout has no .git/yw/run.toml, so no run can start in it. Write one on the machine first.', remedy: null },
  unusable: {
    words: 'What .git/yw/run.toml says there cannot be used, so it is put right on the machine first.',
    remedy: { words: 'This says what is wrong with it:', command: 'yw run preflight' },
  },
});

/** @type {Readonly<Record<Unheard | Closed, Obstacle>>} */
const OBSTACLES = Object.freeze({ ...UNHEARD, ...CLOSED });

/** @param {{ obstacle: Obstacle }} props */
const Told = ({ obstacle: { words, remedy } }) => [words, h(ToRun, { remedy })];

/** Which runs are in the way of a change, and what a person does about them. @type {Readonly<Record<import('./machine-setup.js').InTheWay, { words: string, advice: string }>>} */
const IN_THE_WAY = Object.freeze({
  described: {
    words: 'These runs began with a text that tells why the change is made, and would not go on without it',
    advice: 'Wait until each has opened its pull request and works no more, or stop them.',
  },
  led_by_an_older_yw: {
    words: 'An older yw leads these runs, and they would not go on after the change',
    advice: 'Wait until they are over, or stop them.',
  },
});

/**
 * Why a form was not saved, as it is said by its buttons.
 * @param {{ unsaved: Unsaved, isShown: boolean }} props `isShown` is whether a refused field is there to
 *   say the reason itself
 */
const NotSaved = ({ unsaved, isShown }) => {
  switch (unsaved.is) {
    case 'field':
      return h(Refusal, { why: isShown ? 'Not saved. One field cannot be so, and says why.' : `Not saved: ${unsaved.why}.` });
    case 'moved':
      return h(Refusal, { why: 'Not saved. The file changed after you opened it. What it says now stands beside what you typed: look it over, then save again.' });
    case 'lost':
      return h(Refusal, { why: 'Not saved. The machine did not get the change. Save again.' });
    case 'untold':
      return h(Refusal, { why: 'It is not known whether your profiles changed their names. Those that took the name of another stand here as the file has them now. How long their time limits are is told in .git/yw/run.toml on the machine alone. Look this over, then save again what is missing.' });
    case 'runs_at_work': {
      const { words, advice } = IN_THE_WAY[unsaved.why];
      return h(Refusal, { why: `Not saved. ${words}: ${unsaved.runs.join(', ')}. ${advice}` });
    }
    case 'linked':
      return h(Refusal, { why: 'Not saved. The file there is a link, and yw does not write through one. Change it on the machine.' });
    case 'not_written':
      return h(Refusal, { why: `Not saved. The machine could not write the file. The terminal of ${LISTEN} says why.` });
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
      isUnknown ? 'It is not known whether this was saved. ' : 'Not saved. ',
      h(Told, { obstacle: OBSTACLES[unsaved.why] }),
    ),
    isUnknown ? h('p', { class: 'form-error' }, 'What you typed stays here, and can be changed once that is known.') : null,
  );
};

/** What is said while a form is on its way. */
const BUSY = Object.freeze({
  saving: 'Saving on the machine…',
  looking: 'The machine did not answer. Looking whether it saved this…',
});

/**
 * @param {{ id: string, card: Extract<Card, { kind: 'form' }>, desk: SetupDesk, listener: string }} props
 */
function SetupForm({ id, card, desk, listener }) {
  const { form, busy, unsaved } = card;
  const isUnknown = unsaved?.is === 'unknown';
  const element = useRef(/** @type {HTMLFormElement | null} */ (null));
  const goesOn = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const from = useRef(/** @type {Element | null} */ (null));
  const refused = unsaved?.is === 'field' ? unsaved : null;
  const isShown = refused !== null && placesOf(form.typed).includes(refused.place);
  const filling = {
    id,
    form,
    says: fileSays(form),
    refused,
    type: (/** @type {(typed: import('./machine-setup-form.js').Typed) => import('./machine-setup-form.js').Typed} */ change) => desk.type(listener, change),
  };
  useLayoutEffect(() => {
    if (isFocusLost()) {
      element.current?.querySelector('select')?.focus();
    }
  }, []);
  // What had the focus is locked while the form is on its way: it goes on in the field that was refused or
  // at the button that looks again, or comes back. A field can be gone by then, with its profile.
  useLayoutEffect(() => {
    if (busy !== null) {
      return;
    }
    const field = refused === null ? null : document.getElementById(idAt(filling, refused.place));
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

  /** @param {SubmitEvent} event */
  const onSubmit = (event) => {
    event.preventDefault();
    from.current = document.activeElement;
    desk.save(listener).catch((error) => console.error('yw: how runs work could not be saved', error));
  };
  return h(
    'form',
    { class: 'setup', ref: element, onSubmit, 'aria-label': 'How runs work there', noValidate: true },
    h(
      'p',
      { class: 'hint' },
      'Kept in .git/yw/run.toml of that checkout. A change holds for the runs that begin next, also for those started in its terminal. The checks, the limits, the commands and the remotes are changed in that file alone.',
    ),
    h(Lock, {
      busy: isLocked(card),
      children: [h(Agents, { filling }), h(Steps, { filling }), h(PullRequests, { filling }), h(Branches, { filling })],
    }),
    h(
      'div',
      { class: 'setup__end' },
      h('p', { class: 'form-stops', role: 'status' }, busy === null && isNewToOlder(form)
        ? 'A yw older than this one cannot read such a file and starts no run with it. Update every yw that works in this checkout first.'
        : busy === null ? null : BUSY[busy]),
      unsaved === null ? h(Refusal, { why: '' }) : h(NotSaved, { unsaved, isShown }),
      h(
        'div',
        { class: 'acts' },
        h('button', { type: 'submit', class: 'btn btn--pri', ref: goesOn, disabled: busy !== null }, isUnknown ? 'Look again' : 'Save'),
        h('button', { type: 'button', class: 'btn', disabled: busy !== null, onClick: () => desk.close(listener) }, 'Cancel'),
      ),
    ),
  );
}

/**
 * What is open for a machine.
 * @param {{ id: string, listener: string, card: Card, desk: SetupDesk }} props
 */
export function MachineSetup({ id, listener, card, desk }) {
  const first = useRef(/** @type {HTMLButtonElement | null} */ (null));
  // The button that had the focus is gone with what it stood in.
  useLayoutEffect(() => {
    if (isFocusLost()) {
      first.current?.focus();
    }
  }, [card.kind]);
  if (card.kind === 'form') {
    return h(SetupForm, { id, card, desk, listener });
  }
  const again = () => desk.again(listener).catch((error) => console.error('yw: a machine could not be asked again', error));
  return h(
    'div',
    { class: 'setup' },
    h('p', { role: 'status' }, card.kind === 'reading'
      ? 'Asking the machine how its runs work…'
      : h(Told, { obstacle: OBSTACLES[card.why] })),
    h(
      'div',
      { class: 'acts' },
      card.kind === 'reading' ? null : h('button', { type: 'button', class: 'btn btn--small', ref: first, key: 'again', onClick: again }, 'Ask again'),
      h('button', { type: 'button', class: 'btn btn--small', ref: card.kind === 'reading' ? first : undefined, key: 'close', onClick: () => desk.close(listener) }, 'Close'),
    ),
  );
}
