// @ts-check
/**
 * Saying something to the agent of a run while it works: the form for it under the steps, and what was
 * said and is not heard yet, which can be changed or taken back until the run asks for it. The run asks
 * between two pieces of its work, and once its pull request waits for people, when the viewer has it go
 * on; from then on the words are among its steps. Pictures go with the words. What is typed and not sent
 * stays in sight when the form goes, as it does when words come from another place.
 */

import { filesOfRun } from './files-place.js';
import { ChosenFiles, KeptFiles, PickFiles, useDropZone } from './kanban-attach-view.js';
import { PICTURE_KINDS } from './kanban-attaching.js';
import { ToRun } from './kanban-claim-agents.js';
import { WordPictures } from './kanban-entry-view.js';
import { filledWith } from './kanban-filled.js';
import { Left, Lock, Refusal, entriesOf, sendAtOnce, useSending } from './kanban-form-sending.js';
import { Formatted, When } from './kanban-parts.js';
import { GO_ON } from './kanban-moves.js';
import { wordPicturePath } from './kanban-paths.js';
import {
  LONGEST, chosenFor, heldOf, isChangeOf, isKeptFromOldYw, isSaid, isTooLate, notAmong, picturesOf, roomOfWords, roomToSay, startOf, typedBeside,
} from './kanban-words.js';
import { UPDATE } from './machine-form-view.js';
import { h, useLayoutEffect, useMemo, useRef, useState } from './preact.js';
import { WritingBar } from './writing-bar.js';

/** @typedef {import('./kanban-item.js').Run} Run */
/** @typedef {import('./kanban-steps.js').WaitingWords} WaitingWords */

/** @typedef {import('./kanban-words.js').Room} Room */
/** @typedef {import('./kanban-words.js').RoomOfWords} RoomOfWords */

/** What becomes of the words. @type {Readonly<Record<RoomOfWords, string>>} */
const BECOMES = Object.freeze({
  waits: 'The agent hears it when it is done with what it does now.',
  held: 'The agent asked you something. It hears this once it has your answer.',
  rests: 'The agent hears it once you have the run go on.',
  taken: 'The agent is given it now.',
  unheard: 'The run ended before its agent heard this.',
  gone: 'The run has no claim on the item any more, so its agent does not hear this.',
});

/** What brings the yw of a run one that takes pictures. @type {import('./kanban-start.js').Remedy} */
const TO_UPDATE = Object.freeze({ words: 'This updates it:', command: UPDATE });

/** Why what was typed is not sent, and how it goes. @type {Readonly<Record<Exclude<Room, 'write'>, string>>} */
const UNSENT = Object.freeze({
  waits: 'This is not sent. Change what waits, and it is added to it.',
  held: 'This is not sent. Once the agent has its answer, it can be added to what waits.',
  rests: 'This is not sent. Change what waits, and it is added to it.',
  taken: 'This is not sent. It is back in the form once the agent has the words above.',
  asks: 'This is not sent. It is back in the form once the agent has its answer.',
  unheard: 'The run ended before this was sent.',
  gone: 'This is not sent. The run has no claim on the item any more, so its agent would not hear it.',
  over: 'The run ended before this was sent.',
});

/**
 * @typedef {object} TellProps
 * @property {import('./kanban-store.js').Kanban} kanban
 * @property {import('./kanban-item.js').Item} item
 * @property {Run} run
 */

/** @param {TellProps} props @param {import('./kanban-requests.js').Ask} ask */
const about = ({ kanban, item, run }, ask) => ({
  kanban,
  ask,
  subject: { id: item.id, label: item.ticket.label },
  pick: run.run,
});

/**
 * What was said and is not heard yet.
 * @param {TellProps & { words: WaitingWords, room: RoomOfWords, change: () => void, now: Date }} props
 */
function Waiting({ words, room, change, now, ...props }) {
  const { sending } = props.kanban.progress('untell', props.item.id, props.run.run);
  const undo = () => sendAtOnce(about(props, 'untell'), [['run', props.run.run], ['key', words.key]]);
  const goOn = () => props.kanban.ask('resume', props.item.id, props.run.run);
  const said = useMemo(() => [{ text: words.text, link: null }], [words.text]);
  return [
    h('p', { class: 'tell__head' }, h('b', {}, 'You said'), h('span', { class: 'entry__at' }, h(When, { at: words.saidAt, now }))),
    h(Formatted, { text: said, open: props.kanban.open, class: 'tell__words' }),
    h(WordPictures, { pictures: words.pictures, at: (key) => wordPicturePath(props.run.run, key) }),
    isKeptFromOldYw(room, words)
      ? h(
        'p',
        { class: 'hint', role: 'status' },
        'The yw that runs this is too old to take pictures, so the agent has not heard this. Update it there, or change this and take the picture away.',
        h(ToRun, { remedy: TO_UPDATE }),
      )
      : h('p', { class: 'hint', role: 'status' }, BECOMES[room]),
    room === 'taken' ? null : h(
      'div',
      { class: 'acts' },
      room === 'rests' ? h('button', { type: 'button', class: 'btn btn--pri', disabled: sending, onClick: goOn }, GO_ON.label) : null,
      isTooLate(room) || room === 'held' ? null : h('button', { type: 'button', class: 'btn', disabled: sending, onClick: change }, 'Change it'),
      h('button', { type: 'button', class: 'btn', disabled: sending, onClick: undo }, isTooLate(room) ? 'Put it away' : 'Take it back'),
    ),
  ];
}

/**
 * What was typed and is not sent, with the names of the pictures chosen for it. Once its agent will never
 * hear it, it goes when the person puts it away.
 * @param {{ text: string, pictures: readonly { key: string, name: string }[], room: Exclude<Room, 'write'>, putAway: (() => void) | null }} props
 */
const Unsent = ({ text, pictures, room, putAway }) => [
  h('p', { class: 'tell__head' }, h('b', {}, 'You typed')),
  text === '' ? null : h('p', { class: 'tell__words' }, text),
  pictures.length === 0
    ? null
    : h('ul', { class: 'tell__chosen', 'aria-label': 'Pictures you chose' }, pictures.map(({ key, name }) => h('li', { key }, name))),
  h('p', { class: 'hint', role: 'status' }, UNSENT[room]),
  putAway === null ? null : h('div', { class: 'acts' }, h('button', { type: 'button', class: 'btn', onClick: putAway }, 'Put it away')),
];

/**
 * The form. What waited when it was opened to change it is replaced, with the pictures that were left of it;
 * when the run took that meanwhile, the new words are said on their own.
 * @param {TellProps & { instead: WaitingWords | null, close: (() => void) | null }} props
 */
function Write({ instead, close, ...props }) {
  const { kanban, item, run } = props;
  const form = useRef(/** @type {HTMLFormElement | null} */ (null));
  const field = useRef(/** @type {HTMLTextAreaElement | null} */ (null));
  const button = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const [begun] = useState(() => {
    const typed = filledWith(kanban.draft('tell', item.id, run.run));
    return { text: startOf(typed, instead), held: heldOf(typed, instead) };
  });
  const [held, setHeld] = useState(begun.held);
  const { kept, stayBehind } = picturesOf(held, instead);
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
        h('textarea', {
          ref: field,
          class: 'textarea',
          name: 'text',
          rows: 2,
          required: true,
          maxLength: LONGEST,
          placeholder: 'Tell the agent something',
          'aria-label': 'Tell the agent something',
          'aria-describedby': 'kb-tell-hint',
          defaultValue: begun.text,
          'data-sends': true,
          ...filesOfRun(run.run, run.machine?.id ?? null),
        }),
      ],
    }),
    h(KeptFiles, { files: kept, locked: busy, take: (key) => takeOut([key]), button }),
    h(ChosenFiles, { attaching, button }),
    stayBehind
      ? h('p', { class: 'hint', role: 'status' }, 'The words you were changing do not wait any more. This goes on its own, without their pictures.')
      : null,
    h(Left, { words: left }),
    h(Refusal, { why }),
    h(
      'div',
      { class: 'acts' },
      h('button', { type: 'submit', class: 'btn btn--pri', disabled: busy }, close === null ? 'Tell it' : 'Save'),
      close === null
        ? null
        : h('button', {
          type: 'button',
          class: 'btn',
          onClick: () => {
            kanban.forget('tell', item.id, run.run);
            close();
          },
        }, 'Cancel'),
      h(WritingBar, { field, disabled: busy }),
      h(PickFiles, { attaching, words: 'Add a picture', button, accept: PICTURE_KINDS.join(',') }),
      h('span', { class: 'hint', id: 'kb-tell-hint' }, run.standing.state === 'waiting_for_person'
        ? 'It works on that in the same pull request, once you have the run go on.'
        : 'It hears you between two pieces of its work.'),
    ),
  );
}

/**
 * What the viewer can say to the agent of their run. The focus of a form that went stays here.
 * @param {TellProps & { words: WaitingWords | null, claim: import('./kanban-whose.js').RunClaim, now: Date }} props
 */
export function Tell({ words, claim, now, ...props }) {
  const { kanban, item, run } = props;
  const { done, sending } = kanban.progress('tell', item.id, run.run);
  const undone = kanban.progress('untell', item.id, run.run).done;
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  const [, setForgotten] = useState(0);
  const [changing, setChanging] = useState(/** @type {{ words: WaitingWords, turn: number } | null} */ (null));
  // Words that came from another place are not the ones the person has read and changes.
  const isOutrun = changing !== null && words !== null && words.key !== changing.words.key;
  const isChanging = changing !== null && changing.turn === done && !isOutrun;
  const waiting = words === null ? null : { words, room: roomOfWords(run, words, claim) };
  const room = waiting?.room ?? roomToSay(run, claim);
  const writes = room === 'write' || (waiting !== null && !isTooLate(room) && room !== 'held' && isChanging);
  const typed = filledWith(kanban.draft('tell', item.id, run.run));
  const { files } = kanban.attaching('tell', item.id, run.run).choice;
  const chosen = chosenFor(typed, files, kanban.filesGone('tell', item.id, run.run), words);
  const isChange = isChanging && !writes && (words === null || isChangeOf(typed, chosen, words));
  const text = isChange ? typed.text('text') : typedBeside(typed, words);
  const pictures = notAmong(files, words);
  // A change that was begun goes on once the agent has its answer.
  const stays = isChange && room === 'held' ? 'asks' : room;
  const unsent = stays === 'write' || writes || (text === '' && pictures.length === 0) ? null : { text, pictures, room: stays };
  const isThere = !sending && words !== null && isSaid(typed, chosen, words);
  const seen = useRef({ turns: done + undone, writes });
  useLayoutEffect(() => {
    const { turns, writes: wrote } = seen.current;
    seen.current = { turns: done + undone, writes };
    if ((turns !== done + undone || (wrote && !writes)) && document.activeElement === document.body) {
      box.current?.focus();
    }
  }, [done, undone, writes]);
  useLayoutEffect(() => {
    if (isThere) {
      kanban.forget('tell', item.id, run.run);
    }
  }, [isThere]);
  useLayoutEffect(() => {
    if (isOutrun) {
      setChanging(null);
    }
  }, [isOutrun]);
  // A change left on an earlier visit goes on where it was left.
  const isLeft = words !== null && !isChanging && !sending && isChangeOf(typed, chosen, words);
  useLayoutEffect(() => {
    if (isLeft) {
      setChanging({ words, turn: done });
    }
  }, [isLeft]);

  if (!writes && waiting === null && unsent === null) {
    return null;
  }
  const close = () => setChanging(null);
  const putAway = waiting === null && isTooLate(room) ? () => {
    kanban.forget('tell', item.id, run.run);
    setForgotten((times) => times + 1);
  } : null;
  return h(
    'div',
    { class: 'tell', ref: box, tabIndex: -1, role: 'group', 'aria-label': 'Tell the agent' },
    writes
      ? h(Write, { key: `write ${done}`, ...props, instead: isChanging ? words : null, close: isChanging ? close : null })
      : [
        waiting === null ? null : h(Waiting, { key: waiting.words.key, ...props, ...waiting, change: () => setChanging({ words: waiting.words, turn: done }), now }),
        unsent === null ? null : h(Unsent, { key: 'unsent', ...unsent, putAway }),
      ],
  );
}
