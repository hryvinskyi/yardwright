// @ts-check
/**
 * What is open for a machine in the settings while the person reads and changes its commands: the code of
 * its terminal, the wait for its answer, why it showed nothing, or the form.
 */

import { isFocusLost } from './focus-lost.js';
import { LISTEN, LISTEN_FOR_COMMANDS } from './kanban-control.js';
import { Field } from './kanban-form-parts.js';
import { MachineForm, NoForm, NotSaved, WITHOUT_FILE, tooOldFor, unheardWhile } from './machine-form-view.js';
import { Commands } from './machine-commands-fields.js';
import { isNewToOlder, isShown } from './machine-commands-form.js';
import { fileSays } from './machine-commands-moved.js';
import { h, useLayoutEffect, useRef } from './preact.js';

/** @typedef {import('./machine-commands-desk.js').CommandsDesk} CommandsDesk */
/** @typedef {import('./machine-commands-desk.js').Card} Card */
/** @typedef {import('./machine-commands-desk.js').Closed} Closed */
/** @typedef {import('./machine-commands-desk.js').Unsaved} Unsaved */
/** @typedef {import('./machine-commands-desk.js').CodeRefused} CodeRefused */
/** @typedef {import('./machine-commands.js').RunInTheWay} RunInTheWay */
/** @typedef {import('./machine-form-view.js').Obstacle} Obstacle */

/** How to change the commands of a machine that takes none from here. @type {Obstacle} */
export const IN_FILES = Object.freeze({
  words: 'The commands of this machine are changed in its files.',
  remedy: {
    words: 'To change them from here too, run yw self-update there if its yw does not know --commands-from-browser, then have it listen with:',
    command: LISTEN_FOR_COMMANDS,
  },
});

/** @type {Readonly<Record<import('./machine-form-desk.js').Unheard | Closed, Obstacle>>} */
const OBSTACLES = Object.freeze({
  ...unheardWhile(LISTEN_FOR_COMMANDS),
  ...WITHOUT_FILE,
  not_understood: tooOldFor(LISTEN_FOR_COMMANDS),
  commands: IN_FILES,
  insecure: {
    words: 'This browser cannot seal what it sends from a page without HTTPS, so the commands stay closed here. Open yw at an address that begins with https://, or change the commands on the machine.',
    remedy: null,
  },
  no_code: { words: 'The machine shows its commands to whoever has its code.', remedy: null },
  not_opened: { words: 'The machine has another code now.', remedy: null },
  unread: { words: 'The machine answered something that this page does not know. Reload the page: it may be older than the yw there.', remedy: null },
});

/** The same of a machine that was sent a change and may have made it. @type {typeof OBSTACLES} */
const AFTER_A_CHANGE = Object.freeze({
  ...OBSTACLES,
  commands: {
    words: 'The machine says that it takes no commands from here now. What it has stands in its .git/yw/run.toml.',
    remedy: { words: 'To look from here, have it listen again with:', command: LISTEN_FOR_COMMANDS },
  },
});

/** Why a code opened nothing. @type {Readonly<Record<CodeRefused['why'], string>>} */
const CODE_REFUSED = Object.freeze({
  no_code: 'This is no code. A code has 16 letters and digits, in four groups.',
  not_opened: `Not this code. The right one stands in the terminal where ${LISTEN_FOR_COMMANDS} runs now.`,
  restarted: `The command there was started again, so its code is another one. The new one stands in the terminal where ${LISTEN_FOR_COMMANDS} runs.`,
});

/**
 * The code of a machine. What is typed goes into the field alone, where no copy of the page has it.
 * @param {{ id: string, code: ReturnType<CommandsDesk['code']>, type: (typed: string) => void }} props
 */
function CodeField({ id, code: { typed, refused }, type }) {
  const field = useRef(/** @type {HTMLInputElement | null} */ (null));
  useLayoutEffect(() => {
    if (refused !== null || isFocusLost()) {
      field.current?.focus();
    }
  }, [refused]);
  return h(Field, {
    id,
    label: `Code from the terminal of ${LISTEN}`,
    hint: 'The code is another one each time the command starts. Whoever has it and your token can change what the runs there execute, so give it to nobody.',
    children: [
      h('input', {
        id,
        ref: field,
        class: 'input mono setup__code',
        autocomplete: 'off',
        autocapitalize: 'characters',
        spellcheck: false,
        placeholder: 'XXXX-XXXX-XXXX-XXXX',
        value: typed,
        'aria-invalid': refused === null ? undefined : 'true',
        'aria-describedby': `${refused === null ? '' : `${id}-why `}${id}-hint`,
        onInput: (/** @type {Event} */ { currentTarget }) => {
          if (currentTarget instanceof HTMLInputElement) {
            type(currentTarget.value);
          }
        },
      }),
      refused === null ? null : h('p', { class: 'field-error', id: `${id}-why`, role: 'alert' }, CODE_REFUSED[refused.why]),
    ],
  });
}

/** What a person does before a machine shows its commands. @param {{ id: string, listener: string, desk: CommandsDesk }} props */
const CodeStep = ({ id, listener, desk }) => h(
  'form',
  {
    class: 'setup',
    'aria-label': 'The code of the machine',
    noValidate: true,
    onSubmit: (/** @type {SubmitEvent} */ event) => {
      event.preventDefault();
      desk.again(listener).catch((error) => console.error('yw: a machine could not be asked for its commands', error));
    },
  },
  h(CodeField, { id: `${id}-code`, code: desk.code(listener), type: (typed) => desk.typeCode(listener, typed) }),
  h(
    'div',
    { class: 'acts' },
    h('button', { type: 'submit', class: 'btn btn--pri' }, 'Open'),
    h('button', { type: 'button', class: 'btn', onClick: () => desk.close(listener) }, 'Cancel'),
  ),
);

/**
 * What is said of the runs in the way of a change, before and after their keys. The machine does not tell
 * whether one that compares the commands is at work now, so what becomes of it is said for both cases.
 * @type {Readonly<Record<RunInTheWay['why'], { which: string, becomes: string }>>}
 */
const IN_THE_WAY = Object.freeze({
  compares: {
    which: 'These runs compare the commands with those they began with:',
    becomes: 'A run at work that comes to publish with these commands in the file ends without a pull request: its work stays on its branch, and putting the commands back does not revive it. A run that was interrupted or waits for a person goes on once the commands are again what it began with.',
  },
  led_by_an_older_yw: {
    which: 'An older yw leads these runs, and it cannot read the file after this change:',
    becomes: 'One that comes to publish with such a file ends without a pull request: its work stays on its branch.',
  },
});

/**
 * The runs in the way of a change. They are read before the person decides, so they take the focus.
 * @param {{ runs: readonly RunInTheWay[] }} props
 */
function InTheWay({ runs }) {
  const element = useRef(/** @type {HTMLDivElement | null} */ (null));
  useLayoutEffect(() => {
    element.current?.focus();
  }, [runs]);
  const whys = /** @type {RunInTheWay['why'][]} */ (Object.keys(IN_THE_WAY));
  return h(
    'div',
    { class: 'setup__runs', role: 'alert', tabIndex: -1, ref: element },
    h('p', { class: 'form-error' }, 'Not saved. Runs are in the way.'),
    whys.map((why) => ({ why, of: runs.filter((one) => one.why === why) })).filter(({ of }) => of.length > 0).map(({ why, of }) => h(
      'p',
      { key: why },
      `${IN_THE_WAY[why].which} `,
      of.map(({ run }, at) => [at === 0 ? null : ', ', h('span', { class: 'mono', key: run }, run)]),
      `. ${IN_THE_WAY[why].becomes}`,
    )),
    h('p', {}, 'Wait until they are over, or save anyway.'),
  );
}

/** Why the machine told nothing of the form it was sent, where that is why it was not saved. @param {Unsaved} unsaved */
const obstacleOf = (unsaved) => {
  if (unsaved.is === 'unknown') {
    return AFTER_A_CHANGE[unsaved.why];
  }
  return unsaved.is === 'unheard' || unsaved.is === 'closed' ? OBSTACLES[unsaved.why] : null;
};

/** Whether the machine may have another code by now, so that a look needs the one its terminal shows. @param {Unsaved} unsaved */
const asksForCode = (unsaved) => unsaved.is === 'unknown' && (unsaved.why === 'not_opened' || unsaved.why === 'commands');

/** Why the form was not saved. @param {{ unsaved: Unsaved, isPlaceShown: boolean, id: string, listener: string, desk: CommandsDesk }} props */
const Why = ({ unsaved, isPlaceShown, id, listener, desk }) => {
  if (unsaved.is === 'runs_at_work') {
    return h(InTheWay, { runs: unsaved.runs });
  }
  return [
    h(NotSaved, { key: 'why', unsaved, isShown: isPlaceShown, obstacle: obstacleOf(unsaved), command: LISTEN_FOR_COMMANDS }),
    asksForCode(unsaved)
      ? h(CodeField, { key: 'code', id: `${id}-code`, code: desk.code(listener), type: (typed) => desk.typeCode(listener, typed) })
      : null,
  ];
};

/** The form. @param {{ id: string, listener: string, card: Extract<Card, { kind: 'form' }>, desk: CommandsDesk }} props */
const CommandsForm = ({ id, listener, card, desk }) => {
  const { form, unsaved } = card;
  const refused = unsaved?.is === 'field' ? unsaved : null;
  const filling = {
    id,
    form,
    says: fileSays(form),
    refused,
    type: (/** @type {(typed: import('./machine-commands-form.js').TypedParts) => import('./machine-commands-form.js').TypedParts} */ change) => desk.type(listener, change),
  };
  return h(MachineForm, {
    id,
    label: 'Commands of the runs there',
    says: 'Kept in .git/yw/run.toml of that checkout. They run there as you. A change holds for the runs that begin next, also for those started in its terminal.',
    card,
    refused,
    isNewToOlder: isNewToOlder(form),
    why: unsaved === null ? null : h(Why, { unsaved, isPlaceShown: refused !== null && isShown(form.typed, refused.place), id, listener, desk }),
    instead: unsaved?.is === 'runs_at_work' ? {
      words: 'Save anyway',
      act: () => {
        desk.saveAnyway(listener).catch((error) => console.error('yw: the commands could not be saved', error));
      },
    } : null,
    save: () => desk.save(listener),
    close: () => desk.close(listener),
    children: h(Commands, { filling }),
  });
};

/**
 * What is open for the commands of a machine.
 * @param {{ id: string, listener: string, card: Card, desk: CommandsDesk }} props
 */
export const MachineCommands = ({ id, listener, card, desk }) => {
  if (card.kind === 'form') {
    return h(CommandsForm, { id, listener, card, desk });
  }
  if (card.kind === 'closed' && (card.why === 'no_code' || card.why === 'not_opened')) {
    return h(CodeStep, { id, listener, desk });
  }
  return h(NoForm, {
    kind: card.kind,
    obstacle: card.kind === 'reading' ? null : OBSTACLES[card.why],
    waits: 'Asking the machine for its commands…',
    again: card.kind === 'closed' && card.why === 'insecure' ? null : () => desk.again(listener),
    close: () => desk.close(listener),
  });
};
