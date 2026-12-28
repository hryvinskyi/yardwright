// @ts-check
/**
 * Where a person picks the labels of an item: a field that finds one by its name, a box for each, and the
 * way to keep a new one for the project. The labels of an item in its window change with every press; those
 * of a form go with it.
 */

import { DropList } from './kanban-drop-list.js';
import { filledWith } from './kanban-filled.js';
import { Refusal, isOnItsWay, sendAtOnce } from './kanban-form-sending.js';
import { labelNamed, labelsFor, withChosen } from './kanban-labels.js';
import { Label } from './kanban-label-view.js';
import { Hidden } from './kanban-parts.js';
import { isComposing } from './key-name.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-store.js').Kanban} Kanban */
/** @typedef {import('./kanban-labels.js').Label} ProjectLabel */

/** Why a label was not made, where its name does not stand beside it. @param {string} name @param {string} why */
const notMade = (name, why) => `Label “${name}”: ${why}`;

/**
 * `Enter` in the field presses the label that is meant, or makes the one that is named when nothing is
 * found, and sends no form. A new label is turned on once the project has it, and stays there whatever
 * becomes of the item. Why one was not made stands here while its name is in the field; after that it is
 * told to `say`.
 * @param {{
 *   kanban: Kanban,
 *   labels: readonly ProjectLabel[],
 *   chosen: readonly string[],
 *   isBusy?: (name: string) => boolean,
 *   turn: (name: string, on: boolean) => void,
 *   onMaking?: (name: string) => void,
 *   say?: (words: string) => void,
 * }} props `labels` are the project's; `isBusy` says of a label that its last press is not answered yet;
 *   `onMaking` is told of a new one as it goes on its way; `say` is the board's unless it is given
 */
function LabelPicker({ kanban, labels, chosen, isBusy = () => false, turn, onMaking = () => {}, say = kanban.say }) {
  const [typed, setTyped] = useState('');
  const [asked, setAsked] = useState('');
  const field = useRef(/** @type {HTMLInputElement | null} */ (null));
  const name = labelNamed(typed);
  const { shown, meant, isNew } = labelsFor(withChosen(labels, chosen), name);
  const { sending, refusal } = kanban.progress('make-label', null, name);
  const stands = useRef(/** @type {string | null} */ (name));
  useLayoutEffect(() => {
    stands.current = name;
    return () => {
      stands.current = null;
    };
  }, [name]);
  const press = (/** @type {string} */ one) => {
    if (!isBusy(one)) {
      turn(one, !chosen.includes(one));
    }
  };
  const make = () => {
    // The button goes once the label is there, and the person goes on from the field.
    field.current?.focus();
    if (sending) {
      return;
    }
    setAsked(name);
    onMaking(name);
    kanban.send('make-label', null, filledWith([['name', name]]), [], name).then(
      (answer) => {
        if (answer.kind === 'done') {
          turn(name, true);
          setTyped((now) => (labelNamed(now) === name ? '' : now));
        } else if (answer.kind === 'refused' && stands.current !== name) {
          say(notMade(name, answer.why));
        }
      },
      (error) => console.error('yw: a label could not be made', error),
    );
  };
  return h(
    'div',
    { class: 'label-picker' },
    h('input', {
      ref: field,
      class: 'input',
      autocomplete: 'off',
      placeholder: 'Find or name a label',
      'aria-label': 'Find or name a label',
      value: typed,
      onInput: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLInputElement) {
          setTyped(currentTarget.value);
        }
      },
      onKeyDown: (/** @type {KeyboardEvent} */ event) => {
        if (event.key !== 'Enter' || isComposing(event)) {
          return;
        }
        event.preventDefault();
        if (event.repeat) {
          return;
        }
        if (meant !== null) {
          press(meant.name);
        } else if (isNew && shown.length === 0) {
          make();
        }
      },
    }),
    labels.length === 0 && chosen.length === 0
      ? h('p', { class: 'hint' }, 'The project has no labels yet. Name the first one here.')
      : null,
    shown.length === 0 ? null : h('div', { class: 'label-picker__list', role: 'group', 'aria-label': 'Labels' }, shown.map((label) => h(
      'label',
      { key: label.name, class: 'check' },
      h('input', {
        type: 'checkbox',
        checked: chosen.includes(label.name),
        'aria-disabled': isBusy(label.name) ? 'true' : undefined,
        onClick: (/** @type {MouseEvent} */ event) => {
          if (isBusy(label.name)) {
            event.preventDefault();
          }
        },
        onChange: () => press(label.name),
      }),
      h(Label, { label }),
    ))),
    isNew ? h('button', { type: 'button', class: 'mini', 'aria-disabled': sending ? 'true' : undefined, onClick: make }, `Create “${name}”`) : null,
    h(Refusal, { why: sending || !isNew || asked !== name ? '' : refusal?.why ?? '' }),
  );
}

/**
 * The labels of an item, in its window, and the way to change them.
 * @param {{ kanban: Kanban, item: import('./kanban-item.js').Item, labels: readonly ProjectLabel[], writable: boolean }} props
 *   `labels` are the project's
 */
export function ItemLabels({ kanban, item: { id, ticket, labels: own }, labels, writable }) {
  const chosen = own.map(({ name }) => name);
  const about = (/** @type {string} */ name) => /** @type {const} */ ({ kanban, ask: 'label', subject: { id, label: ticket.label }, pick: name });
  return [
    own.map((label) => h(Label, { key: label.name, label })),
    !writable ? null : h(DropList, {
      class: 'mini',
      words: [own.length === 0 ? 'Add' : 'Change', h(Hidden, { children: ' labels' }), '…'],
      children: () => h(LabelPicker, {
        kanban,
        labels,
        chosen,
        isBusy: (name) => isOnItsWay(about(name)),
        turn: (name, on) => sendAtOnce(about(name), [['label', name], ['given', on ? 'yes' : '']]),
      }),
    }),
  ];
}

/**
 * The request that makes a label of this name.
 * @param {Kanban} kanban
 * @param {string} name
 */
const making = (kanban, name) => /** @type {const} */ ({ kanban, ask: 'make-label', subject: null, pick: name });

/** The field of a form that names a label it waits for, which the project was asked to keep. */
const AWAITED = 'new-label';

/**
 * Whether a form waits for a label that is being made.
 * @param {Kanban} kanban
 * @param {import('./kanban-filled.js').Entries} entries what the form holds
 */
export const awaitsLabel = (kanban, entries) => entries.some(([field, name]) => field === AWAITED && isOnItsWay(making(kanban, name)));

/**
 * The labels of a form, in its fields `label`. One that is made here is chosen once the project has it.
 * Until then the form waits for it, also when it is closed and opened again meanwhile, and one that was not
 * made is never chosen by itself. Of a form that is opened after the answer came, the project's labels
 * tell what that was.
 * A press changes the fields only once they are drawn again, so the form is told of it then.
 * @param {{ kanban: Kanban, labels: readonly ProjectLabel[], kept: import('./kanban-filled.js').Filled }} props
 *   `labels` are the project's, and `kept` is what the form held when it was opened
 */
export function LabelsField({ kanban, labels, kept }) {
  const isBeingMade = (/** @type {string} */ name) => isOnItsWay(making(kanban, name));
  const [awaited, setAwaited] = useState(() => kept.all(AWAITED).filter(isBeingMade));
  const [picked, setPicked] = useState(() => {
    const made = (/** @type {string} */ name) => !isBeingMade(name) && labels.some((label) => label.name === name);
    return [...kept.all('label'), ...kept.all(AWAITED).filter(made)];
  });
  // Of these no field says any more how they end: the form that asked for them is gone.
  const [inherited] = useState(awaited);
  const [missed, setMissed] = useState(/** @type {readonly string[]} */ ([]));
  const written = JSON.stringify([picked, awaited]);
  const told = useRef(written);
  const stands = useRef(true);
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  const answered = awaited.filter((name) => !isBeingMade(name));
  const turn = (/** @type {string} */ name, /** @type {boolean} */ on) =>
    setPicked((now) => [...now.filter((one) => one !== name), ...(on ? [name] : [])]);
  const miss = (/** @type {string} */ words) => setMissed((now) => [...now, words]);
  useLayoutEffect(() => () => {
    stands.current = false;
  }, []);
  useLayoutEffect(() => {
    if (answered.length === 0) {
      return;
    }
    setAwaited((now) => now.filter((name) => !answered.includes(name)));
    for (const name of answered) {
      const { refusal } = kanban.progress('make-label', null, name);
      if (refusal === null) {
        turn(name, true);
      } else if (inherited.includes(name)) {
        miss(notMade(name, refusal.why));
      }
    }
  });
  useLayoutEffect(() => {
    if (told.current !== written) {
      told.current = written;
      box.current?.dispatchEvent(new Event('input', { bubbles: true }));
    }
  }, [written]);
  return h(
    'div',
    { class: 'field', role: 'group', 'aria-labelledby': 'kb-labels', ref: box },
    h('span', { class: 'field__name', id: 'kb-labels' }, 'Labels'),
    picked.map((name) => h('input', { key: `picked ${name}`, type: 'hidden', name: 'label', value: name })),
    awaited.map((name) => h('input', { key: `awaited ${name}`, type: 'hidden', name: AWAITED, value: name })),
    h(LabelPicker, {
      kanban,
      labels,
      chosen: [...picked, ...awaited],
      isBusy: isBeingMade,
      onMaking: (name) => {
        setMissed([]);
        setAwaited((now) => [...now, name]);
      },
      say: (words) => (stands.current ? miss(words) : kanban.say(words)),
      turn,
    }),
    h(Refusal, { why: missed.join(' ') }),
  );
}
