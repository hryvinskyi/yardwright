// @ts-check
/**
 * The form in which a person says something to the agent of a run, or changes what waits to be heard, with
 * the pictures that go with it and what the person asks for together with it.
 */

import { SendButton } from './connection-view.js';
import { filesOfRun } from './files-place.js';
import { ChosenFiles, KeptFiles, PickFiles, useDropZone } from './kanban-attach-view.js';
import { PICTURE_KINDS } from './kanban-attaching.js';
import { filledWith, placeOfRunPicked } from './kanban-filled.js';
import { Left, Lock, Refusal, entriesOf, useSending } from './kanban-form-sending.js';
import { withFindings } from './kanban-findings.js';
import { isToGoBack, leftOutOfBack } from './kanban-tell-change.js';
import { startWish } from './kanban-tell-wish.js';
import { WishButton, WishChoices, useWish } from './kanban-tell-wish-view.js';
import { placeNamed } from './kanban-turns.js';
import { aloneText, heldOf, picturesOf, startOf } from './kanban-words-form.js';
import { LONGEST } from './kanban-words.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tellOffer } from './tell-commands.js';
import { tr } from './translate.js';
import { WritingBar } from './writing-bar.js';

/** @typedef {import('./kanban-item.js').Run} Run */
/** @typedef {import('./kanban-steps.js').WaitingWords} WaitingWords */

/**
 * @typedef {object} TellProps
 * @property {import('./kanban-store.js').Kanban} kanban
 * @property {import('./kanban-item.js').Item} item
 * @property {Run} run
 */

/**
 * What another agent or a new session is asked for by.
 * @typedef {object} Asking
 * @property {import('./kanban-control.js').Known} control what the viewer's machines do
 * @property {number} advised how often the person took the advice to start a new session
 */

/**
 * What a reviewer found, on its way into the form.
 * @typedef {object} Handing
 * @property {string | null} handed the findings that the person chose for the agent
 * @property {() => void} onTaken once they stand in the form
 */

/** What a request about the words of a run is made of. @param {TellProps} props @param {import('./kanban-requests.js').Ask} ask */
export const about = ({ kanban, item, run }, ask) => ({
  kanban,
  ask,
  subject: { id: item.id, label: item.ticket.label },
  pick: run.run,
});

/** When the agent hears what is written. @param {Run} run */
function hintOf({ standing: { state }, wishes }) {
  if (state === 'waiting_for_person') {
    return tr('It works on that in the same pull request, once you have the run go on.');
  }
  return state === 'reviewing' && wishes?.takes.includes('review') === true
    ? tr('It hears you once the review is over.')
    : tr('It hears you between two pieces of its work.');
}

/** The field that says that the words a form changes are to have the run go back. */
const GOES_BACK = 'goes_back';

/**
 * The form. What waited when it was opened to change it is replaced, with the pictures that were left of it;
 * when the run took that meanwhile, the new words are said on their own. A change of words that the run goes
 * back with says nothing of that, so the run still does.
 * @param {TellProps & Asking & Handing & {
 *   instead: WaitingWords | null, close: (() => void) | null, askReview: (() => void) | null,
 *   back: import('./kanban-back.js').BackAsk | null, steps: readonly import('./kanban-steps.js').Step[], now: Date,
 *   offerActions: import('./command-offer.js').FieldCommands['offer'],
 * }} props `askReview` asks for a review; `null` while none can be asked for. `back` says from where the run
 *   can go back, and `steps` are those that are read
 */
export function Write({ instead, close, control, advised, handed, onTaken, askReview, back, steps, now, offerActions, ...props }) {
  const { kanban, item, run } = props;
  const form = useRef(/** @type {HTMLFormElement | null} */ (null));
  const field = useRef(/** @type {HTMLTextAreaElement | null} */ (null));
  const button = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const [begun] = useState(() => {
    const typed = filledWith(kanban.draft('tell', item.id, run.run));
    return { text: startOf(typed, instead), held: heldOf(typed, instead), wish: startWish(typed, instead), goesBack: typed.text(GOES_BACK) !== '' && typed.text('text') !== '' };
  });
  const [held, setHeld] = useState(begun.held);
  const { kept, stayBehind } = picturesOf(held, instead);
  const isBack = isToGoBack(instead);
  const wasBack = useRef(begun.goesBack);
  wasBack.current ||= isBack;
  const alone = aloneText({ pictures: stayBehind, back: wasBack.current && !isBack });
  const { busy, waits, why, left, lacking, onTyped, onSubmit } = useSending(about(props, 'tell'));

  /** Keeps what stands in the form, without the pictures that go out of it now. @param {readonly string[]} [out] their keys */
  const keep = (out = []) => {
    if (form.current !== null) {
      const entries = entriesOf(form.current).filter(([name, value]) => name !== 'picture' || !out.includes(value));
      kanban.keep('tell', item.id, entries, run.run);
    }
  };
  /** @param {readonly string[]} out the keys of the pictures that go out of the form */
  const takeOut = (out) => {
    keep(out);
    setHeld((before) => before.filter((key) => !out.includes(key)));
    onTyped();
  };
  const { entries, choice, turn, show, ...asking } = useWish({
    ground: { run, control, areas: item.areas.map(({ full }) => full) },
    begun: begun.wish,
    advised,
    // A form that is being sent is locked, and its fields are not read.
    keep: () => {
      if (!busy) {
        keep();
      }
    },
    write: () => field.current?.focus(),
  });
  const leftOut = leftOutOfBack(instead, asking.chosen);
  const chosen = kanban.attaching('tell', item.id, run.run, kept.length);
  /**
   * Does it, and keeps the form with it: a picture can be all that a person changes, and the form has to
   * know by then which words they change.
   * @template {readonly unknown[]} A
   * @template R
   * @param {(...given: A) => R} act
   */
  const keptWith = (act) => (/** @type {A} */ ...given) => {
    keep();
    return act(...given);
  };
  const attaching = { ...chosen, add: keptWith(chosen.add), paste: keptWith(chosen.paste), take: keptWith(chosen.take) };
  const { over, takes } = useDropZone(attaching);
  useLayoutEffect(() => offerActions(() => [{
    field: field.current,
    offered: (typed) => tellOffer(typed, {
      choice: isBack ? null : choice,
      back,
      run,
      steps,
      now,
      choose: show,
      askReview,
      goBack: (place) => kanban.ask('go-back', item.id, placeOfRunPicked(run.run, placeNamed(place))),
    }),
  }]));
  useLayoutEffect(() => {
    if (lacking.some((key) => held.includes(key))) {
      takeOut(lacking);
    }
  }, [lacking]);
  useLayoutEffect(() => {
    // The form can come back by itself, while the person writes somewhere else: they do not when the
    // focus is on what holds the form.
    if (close !== null && document.activeElement?.contains(field.current) === true) {
      field.current?.focus();
      field.current?.setSelectionRange(field.current.value.length, field.current.value.length);
    }
  }, []);
  useLayoutEffect(() => {
    const text = field.current;
    if (handed !== null && text !== null) {
      text.value = withFindings(text.value, handed);
      keep();
      onTyped();
      text.focus();
      text.setSelectionRange(text.value.length, text.value.length);
      text.scrollTop = text.scrollHeight;
      onTaken();
    }
  }, [handed]);
  return h(
    'form',
    {
      class: `reply${over ? ' is-over' : ''}`,
      ref: form,
      ...takes,
      onSubmit,
      onInput: () => {
        keep();
        onTyped();
      },
    },
    h(Lock, {
      busy,
      waits,
      children: [
        h('input', { type: 'hidden', name: 'run', value: run.run }),
        h('input', { type: 'hidden', name: 'instead_of', value: instead !== null && !instead.taken ? instead.key : '' }),
        kept.map(({ key }) => h('input', { key, type: 'hidden', name: 'picture', value: key })),
        wasBack.current ? h('input', { type: 'hidden', name: GOES_BACK, value: 'yes' }) : null,
        isBack ? null : entries.map(([name, value]) => h('input', { key: `${name} ${value}`, type: 'hidden', name, value })),
        h('textarea', {
          ref: field,
          class: 'textarea',
          name: 'text',
          rows: 2,
          required: true,
          maxLength: LONGEST,
          placeholder: tr('Tell the agent something'),
          'aria-label': tr('Tell the agent something'),
          'aria-describedby': 'kb-tell-hint',
          defaultValue: begun.text,
          'data-sends': true,
          'data-actions': true,
          ...filesOfRun(run.run, run.machine?.id ?? null),
        }),
      ],
    }),
    h(KeptFiles, { files: kept, locked: busy, take: (key) => takeOut([key]), button }),
    h(ChosenFiles, { attaching, button }),
    alone === '' ? null : h('p', { class: 'hint', role: 'status' }, alone),
    leftOut === '' ? null : h('p', { class: 'hint', role: 'status' }, leftOut),
    h(Left, { words: left }),
    h(Refusal, { why }),
    h(
      'div',
      { class: 'acts' },
      h(SendButton, { type: 'submit', class: 'btn btn--pri', disabled: busy }, close === null ? tr('Tell it') : tr('Save')),
      close === null
        ? null
        : h('button', {
          type: 'button',
          class: 'btn',
          onClick: () => {
            kanban.forget('tell', item.id, run.run);
            close();
          },
        }, tr('Cancel')),
      isBack ? null : h(WishButton, { choice, open: asking.open, turn, disabled: busy }),
      h(WritingBar, { field, disabled: busy }),
      h(PickFiles, { attaching, words: tr('Add a picture'), button, accept: PICTURE_KINDS.join(',') }),
      askReview === null ? null : h('button', { type: 'button', class: 'mini', onClick: askReview }, tr('Ask for a review…')),
      h('span', { class: 'hint', id: 'kb-tell-hint' }, isBack ? tr('Where the run goes back to stays as you chose it.') : hintOf(run)),
    ),
    isBack ? null : h(WishChoices, { choice, ...asking, disabled: busy }),
  );
}
