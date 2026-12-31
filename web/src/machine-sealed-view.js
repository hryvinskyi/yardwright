// @ts-check
/**
 * What the forms look like that a machine opens with the code of its terminal, whatever they change: the
 * code, why the machine shows nothing, and what stands in the way of a change.
 */

import { isFocusLost } from './focus-lost.js';
import { LISTEN, LISTEN_FOR_COMMANDS } from './kanban-control.js';
import { Field } from './kanban-form-parts.js';
import { MachineForm, NoForm, NotSaved, tooOldFor, unheardWhile } from './machine-form-view.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */
/** @typedef {import('./machine-form-view.js').Obstacle} Obstacle */
/** @typedef {import('./machine-form-desk.js').Unheard} Unheard */
/** @typedef {import('./machine-codes.js').CodeRefused} CodeRefused */
/** @typedef {import('./machine-sealed-desk.js').SealedActs} SealedActs */
/** @typedef {import('./machine-with-code.js').CodeActs} CodeActs */
/** @typedef {import('./machine-sealed-desk.js').Locked} Locked */
/** @typedef {import('./machine-sealed-desk.js').RunsInTheWay} RunsInTheWay */

/** Why a machine that answered shows nothing, whichever form is asked for. @typedef {Locked | 'not_understood'} Untold */

/** How to change what a machine executes that takes no change of it from here. @type {Obstacle} */
export const IN_FILES = Object.freeze({
  words: tr('The worktrees, what the agents get and the commands of this machine are changed in its files.'),
  remedy: {
    words: tr('To change them from here too, run yw self-update there if its yw does not know --commands-from-browser, then have it listen with:'),
    command: LISTEN_FOR_COMMANDS,
  },
});

/**
 * What is said of a machine that shows nothing, while a person asks for it and after it was sent a change
 * that it may have made.
 * @template {string} C
 * @param {{ what: string, file: string, own: Readonly<Record<C, Obstacle>> }} form `what` the machine shows, the `file`
 *   it stands in, and why this form alone is not shown
 * @returns {{ now: Readonly<Record<Unheard | Untold | C, Obstacle>>, after: Readonly<Record<Unheard | Untold | C, Obstacle>> }}
 */
export function obstaclesOf({ what, file, own }) {
  const now = {
    ...unheardWhile(LISTEN_FOR_COMMANDS),
    ...own,
    not_understood: tooOldFor(LISTEN_FOR_COMMANDS),
    commands: IN_FILES,
    insecure: {
      words: tr('This browser cannot seal what it sends from a page without HTTPS, so the {what} stay closed here. Open yw at an address that begins with https://, or change the {what} on the machine.', { what }),
      remedy: null,
    },
    no_code: { words: tr('The machine shows its {what} to whoever has its code.', { what }), remedy: null },
    not_opened: { words: tr('The machine has another code now.'), remedy: null },
    unread: { words: tr('The machine answered something that this page does not know. Reload the page: it may be older than the yw there.'), remedy: null },
  };
  return {
    now,
    after: {
      ...now,
      commands: {
        words: tr('The machine says that it takes no commands from here now. What it has stands in its {file}.', { file }),
        remedy: { words: tr('To look from here, have it listen again with:'), command: LISTEN_FOR_COMMANDS },
      },
    },
  };
}

/** Why a code opened nothing. @type {Readonly<Record<CodeRefused['why'], string>>} */
const CODE_REFUSED = Object.freeze({
  no_code: tr('This is no code. A code has 16 letters and digits, in four groups.'),
  not_opened: tr('Not this code. The right one stands in the terminal where {command} runs now.', { command: LISTEN_FOR_COMMANDS }),
  restarted: tr('The command there was started again, so its code is another one. The new one stands in the terminal where {command} runs.', { command: LISTEN_FOR_COMMANDS }),
});

/**
 * The code of a machine. What is typed goes into the field alone, where no copy of the page has it.
 * @param {{ id: string, listener: string, desk: Pick<CodeActs, 'code' | 'typeCode'> }} props
 */
function CodeField({ id, listener, desk }) {
  const { typed, refused } = desk.code(listener);
  const field = useRef(/** @type {HTMLInputElement | null} */ (null));
  useLayoutEffect(() => {
    if (refused !== null || isFocusLost()) {
      field.current?.focus();
    }
  }, [refused]);
  return h(Field, {
    id,
    label: tr('Code from the terminal of {command}', { command: LISTEN }),
    hint: tr('The code is another one each time the command starts. Whoever has it and your token changes what the runs there execute, sees what the project there says of its commands, and reads what the agents are given, passwords too. Give it to nobody.'),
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
            desk.typeCode(listener, currentTarget.value);
          }
        },
      }),
      refused === null ? null : h('p', { class: 'field-error', id: `${id}-why`, role: 'alert' }, CODE_REFUSED[refused.why]),
    ],
  });
}

/** What a person does before a machine shows what it has. @param {{ id: string, listener: string, desk: CodeActs }} props */
const CodeStep = ({ id, listener, desk }) => h(
  'form',
  {
    class: 'setup',
    'aria-label': tr('The code of the machine'),
    noValidate: true,
    onSubmit: (/** @type {SubmitEvent} */ event) => {
      event.preventDefault();
      desk.again(listener).catch((error) => console.error('yw: a machine could not be asked with its code', error));
    },
  },
  h(CodeField, { id: `${id}-code`, listener, desk }),
  h(
    'div',
    { class: 'acts' },
    h('button', { type: 'submit', class: 'btn btn--pri' }, tr('Open')),
    h('button', { type: 'button', class: 'btn', onClick: () => desk.close(listener) }, tr('Cancel')),
  ),
);

/**
 * What of a refused change is read before the person decides, so it takes the focus.
 * @param {{ of: unknown, says: string, children?: Children }} props `of` is what it tells: the focus goes there
 *   again when that is another
 */
export function ReadFirst({ of, says, children }) {
  const element = useRef(/** @type {HTMLDivElement | null} */ (null));
  useLayoutEffect(() => {
    element.current?.focus();
  }, [of]);
  return h(
    'div',
    { class: 'setup__runs', role: 'alert', tabIndex: -1, ref: element },
    h('p', { class: 'form-error' }, says),
    children,
  );
}

/** What is said of runs in the way of a change, before and after their keys. @typedef {{ which: string, becomes: string }} WhyInTheWay */

/** What is said where the file begins to say what the yw of a run does not know. @type {WhyInTheWay} */
export const LED_BY_AN_OLDER_YW = Object.freeze({
  which: tr('An older yw leads these runs, and it cannot read the file after this change:'),
  becomes: tr('One that comes to publish with such a file ends without a pull request: its work stays on its branch.'),
});

/**
 * The runs in the way of a change.
 * @param {{ runs: RunsInTheWay['runs'], whys: Readonly<Record<string, WhyInTheWay>> }} props
 */
const InTheWay = ({ runs, whys }) => h(
  ReadFirst,
  { of: runs, says: tr('Not saved. Runs are in the way.') },
  Object.entries(whys).map(([why, words]) => ({ why, words, of: runs.filter((one) => one.why === why) })).filter(({ of }) => of.length > 0).map(({ why, words, of }) => h(
    'p',
    { key: why },
    `${words.which} `,
    of.map(({ run }, at) => [at === 0 ? null : ', ', h('span', { class: 'mono', key: run }, run)]),
    `. ${words.becomes}`,
  )),
  h('p', {}, tr('Wait until they are over, or save anyway.')),
);

/**
 * Why a form was not saved.
 * @template {string} C
 * @typedef {import('./machine-form-desk.js').Unsaved<C, RunsInTheWay | import('./machine-form-view.js').OfFile>} Unsaved
 */

/**
 * Why the machine told nothing of the form it was sent, where that is why it was not saved.
 * @template {string} C
 * @param {ReturnType<typeof obstaclesOf<C>>} obstacles
 * @param {Unsaved<Untold | C>} unsaved
 */
export const obstacleOf = ({ now, after }, unsaved) => {
  if (unsaved.is === 'unknown') {
    return after[unsaved.why];
  }
  return unsaved.is === 'unheard' || unsaved.is === 'closed' ? now[unsaved.why] : null;
};

/** Whether the machine may have another code by now, so that a look needs the one its terminal shows. @param {Unsaved<string>} unsaved */
const asksForCode = (unsaved) => unsaved.is === 'unknown' && (unsaved.why === 'not_opened' || unsaved.why === 'commands');

/**
 * Why a form was not saved, as it is said by its buttons.
 * @param {{
 *   id: string,
 *   listener: string,
 *   desk: SealedActs,
 *   unsaved: Unsaved<string>,
 *   isShown: boolean,
 *   obstacle: Obstacle | null,
 *   whys: Readonly<Record<string, WhyInTheWay>>,
 * }} props `isShown` is whether a refused field is there to say the reason itself, and `whys` what is said of runs
 *   in the way
 */
export const SealedWhy = ({ id, listener, desk, unsaved, isShown, obstacle, whys }) => {
  if (unsaved.is === 'runs_at_work') {
    return h(InTheWay, { runs: unsaved.runs, whys });
  }
  return [
    h(NotSaved, { key: 'why', unsaved, isShown, obstacle, command: LISTEN_FOR_COMMANDS }),
    asksForCode(unsaved) ? h(CodeField, { key: 'code', id: `${id}-code`, listener, desk }) : null,
  ];
};

/**
 * The form that a machine opened.
 * @param {{
 *   id: string,
 *   listener: string,
 *   desk: SealedActs,
 *   label: string,
 *   says: string,
 *   card: { busy: 'saving' | 'looking' | null, unsaved: { is: string } | null },
 *   refused: { place: string } | null,
 *   isNewToOlder: boolean,
 *   why: Children,
 *   children: Children,
 * }} props as those of any form of a machine
 */
export const SealedForm = ({ listener, desk, card, ...form }) => h(MachineForm, {
  ...form,
  card,
  instead: card.unsaved?.is === 'runs_at_work' ? {
    words: tr('Save anyway'),
    act: () => {
      desk.saveAnyway(listener).catch((error) => console.error('yw: a form could not be saved on a machine', error));
    },
  } : null,
  save: () => desk.save(listener),
  close: () => desk.close(listener),
});

/**
 * What stands in place of a form that is not open: the code, the wait, or why the machine showed nothing.
 * @param {{
 *   id: string,
 *   listener: string,
 *   desk: CodeActs,
 *   card: { kind: 'reading' } | { kind: 'unheard' | 'closed', why: string },
 *   obstacle: Obstacle | null,
 *   waits: string,
 * }} props `obstacle` is why there is no form, `null` while the machine is asked, which `waits` says
 */
export const NotOpen = ({ id, listener, desk, card, obstacle, waits }) => {
  const why = card.kind === 'closed' ? card.why : null;
  if (why === 'no_code' || why === 'not_opened') {
    return h(CodeStep, { id, listener, desk });
  }
  return h(NoForm, {
    kind: card.kind,
    obstacle,
    waits,
    again: why === 'insecure' ? null : () => desk.again(listener),
    close: () => desk.close(listener),
  });
};
