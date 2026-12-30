// @ts-check
/**
 * Where a person picks the labels of an item: a field that finds one by its name, a box for each, and the
 * way to keep a new one for the project. The labels of an item in its window change with every press; those
 * of a form go with it.
 */

import { SendButton } from './connection-view.js';
import { madeMeanwhile, notMade, useAwaitedLabels } from './kanban-awaited-labels.js';
import { DropList } from './kanban-drop-list.js';
import { filledWith } from './kanban-filled.js';
import { Refusal, isOnItsWay, sendAtOnce } from './kanban-form-sending.js';
import { labelNamed, labelsFor, withChosen } from './kanban-labels.js';
import { Label } from './kanban-label-view.js';
import { Hidden } from './kanban-parts.js';
import { isComposing } from './key-name.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-store.js').Kanban} Kanban */
/** @typedef {import('./kanban-labels.js').Label} ProjectLabel */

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
 *   onNotMade?: (name: string) => void,
 *   say?: (words: string) => void,
 * }} props `labels` are the project's; `isBusy` says of a label that its last press is not answered yet;
 *   `onMaking` is told of a new one as it goes on its way, and `onNotMade` when it was refused; `say` is the
 *   board's unless it is given
 */
function LabelPicker({ kanban, labels, chosen, isBusy = () => false, turn, onMaking = () => {}, onNotMade = () => {}, say = kanban.say }) {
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
          return;
        }
        onNotMade(name);
        if (stands.current !== name) {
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
      placeholder: tr('Find or name a label'),
      'aria-label': tr('Find or name a label'),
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
      ? h('p', { class: 'hint' }, tr('The project has no labels yet. Name the first one here.'))
      : null,
    shown.length === 0 ? null : h('div', { class: 'label-picker__list', role: 'group', 'aria-label': tr('Labels') }, shown.map((label) => h(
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
    isNew ? h(SendButton, { type: 'button', class: 'mini', 'aria-disabled': sending ? 'true' : undefined, onClick: make }, tr('Create “{name}”', { name })) : null,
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
      words: [own.length === 0 ? tr('Add') : tr('Change'), h(Hidden, { children: ` ${tr('labels')}` }), '…'],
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
 * The labels of a form, in its fields `label`. One that is made here is chosen once the project has it, and
 * until then the form waits for it.
 * A press changes the fields only once they are drawn again, so the form is told of it then.
 * @param {{
 *   kanban: Kanban,
 *   labels: readonly ProjectLabel[],
 *   kept: import('./kanban-filled.js').Filled,
 *   onNotMade: (name: string) => void,
 * }} props `labels` are the project's, and `kept` is what the form held when it was opened; `onNotMade` is
 *   told of one that was asked for here and not made, also when the form is gone by then
 */
export function LabelsField({ kanban, labels, kept, onNotMade }) {
  const [picked, setPicked] = useState(() => [...kept.all('label'), ...madeMeanwhile(kanban, kept, labels)]);
  const turn = (/** @type {string} */ name, /** @type {boolean} */ on) =>
    setPicked((now) => [...now.filter((one) => one !== name), ...(on ? [name] : [])]);
  const { awaited, fields, why, isBusy, follow, say } = useAwaitedLabels({ kanban, kept, onMade: (name) => turn(name, true) });
  const written = JSON.stringify([picked, awaited]);
  const told = useRef(written);
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  useLayoutEffect(() => {
    if (told.current !== written) {
      told.current = written;
      box.current?.dispatchEvent(new Event('input', { bubbles: true }));
    }
  }, [written]);
  return h(
    'div',
    { class: 'field', role: 'group', 'aria-labelledby': 'kb-labels', ref: box },
    h('span', { class: 'field__name', id: 'kb-labels' }, tr('Labels')),
    picked.map((name) => h('input', { key: `picked ${name}`, type: 'hidden', name: 'label', value: name })),
    fields,
    h(LabelPicker, { kanban, labels, chosen: [...picked, ...awaited], isBusy, onMaking: follow, onNotMade, say, turn }),
    h(Refusal, { why }),
  );
}
