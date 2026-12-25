// @ts-check
/**
 * Saying something to the agent of a run while it works: the form for it under the steps, and what was
 * said and is not heard yet, which can be changed or taken back until the run asks for it. The run asks
 * between two pieces of its work, and once its pull request waits for people, when the viewer has it go
 * on; from then on the words are among its steps. What is typed and not sent stays in sight when the form
 * goes, as it does when words come from another place.
 */

import { filledWith } from './kanban-filled.js';
import { Lock, Refusal, entriesOf, sendAtOnce, useSending } from './kanban-form-sending.js';
import { When } from './kanban-parts.js';
import { GO_ON } from './kanban-moves.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-item.js').Run} Run */
/** @typedef {import('./kanban-steps.js').WaitingWords} WaitingWords */

/** The most characters that are said at once. */
const LONGEST = 8000;

/**
 * What a person can do about saying something: write it, change or take back what waits, only take it
 * back while the agent asks, have a run that rests go on with it, wait until it is heard, put away what a
 * run that is over never heard, or nothing, while the agent asks and once the run is over.
 * @typedef {'write' | 'waits' | 'held' | 'rests' | 'taken' | 'unheard' | 'asks' | 'over'} Room
 */

/** The rooms of words that wait. @typedef {Exclude<Room, 'write' | 'asks' | 'over'>} RoomOfWords */

/**
 * What there is to do while nothing waits. An agent that waits for an answer hears that and nothing else.
 * @param {Pick<Run, 'standing' | 'ended'>} run
 * @returns {Exclude<Room, RoomOfWords>}
 */
export function roomToSay({ standing, ended }) {
  if (ended !== null) {
    return 'over';
  }
  return standing.state === 'waiting_for_answer' ? 'asks' : 'write';
}

/**
 * What there is to do about words that wait to be heard.
 * @param {Pick<Run, 'standing' | 'ended'>} run
 * @param {Pick<WaitingWords, 'taken'>} words
 * @returns {RoomOfWords}
 */
export function roomOfWords({ standing, ended }, { taken }) {
  if (ended !== null) {
    return 'unheard';
  }
  if (taken) {
    return 'taken';
  }
  if (standing.state === 'waiting_for_answer') {
    return 'held';
  }
  return standing.state === 'waiting_for_person' ? 'rests' : 'waits';
}

/**
 * What was typed and is not among the words that wait: neither those words, nor how they are being
 * changed.
 * @param {import('./kanban-filled.js').Filled} typed
 * @param {Pick<WaitingWords, 'key' | 'text'> | null} words
 * @returns {string} `''` when there is none
 */
export function typedBeside(typed, words) {
  const text = typed.text('text');
  return words !== null && (text === words.text || typed.text('instead_of') === words.key) ? '' : text;
}

/**
 * What the form begins with: what was typed into it, after the words it changes when it was typed
 * beside them.
 * @param {import('./kanban-filled.js').Filled} typed
 * @param {Pick<WaitingWords, 'key' | 'text'> | null} words the words it changes
 * @returns {string}
 */
export function startOf(typed, words) {
  const beside = typedBeside(typed, words);
  return words === null || beside === '' ? typed.text('text') || words?.text || '' : `${words.text}\n\n${beside}`;
}

/** What becomes of the words. @type {Readonly<Record<RoomOfWords, string>>} */
const BECOMES = Object.freeze({
  waits: 'The agent hears it when it is done with what it does now.',
  held: 'The agent asked you something. It hears this once it has your answer.',
  rests: 'The agent hears it once you have the run go on.',
  taken: 'The agent is given it now.',
  unheard: 'The run ended before its agent heard this.',
});

/** Why what was typed is not sent, and how it goes. @type {Readonly<Record<Exclude<Room, 'write'>, string>>} */
const UNSENT = Object.freeze({
  waits: 'This is not sent. Change what waits, and it is added to it.',
  held: 'This is not sent. Once the agent has its answer, it can be added to what waits.',
  rests: 'This is not sent. Change what waits, and it is added to it.',
  taken: 'This is not sent. It is back in the form once the agent has the words above.',
  asks: 'This is not sent. It is back in the form once the agent has its answer.',
  unheard: 'The run ended before this was sent.',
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
  return [
    h('p', { class: 'tell__head' }, h('b', {}, 'You said'), h('span', { class: 'entry__at' }, h(When, { at: words.saidAt, now }))),
    h('p', { class: 'tell__words' }, words.text),
    h('p', { class: 'hint', role: 'status' }, BECOMES[room]),
    room === 'taken' ? null : h(
      'div',
      { class: 'acts' },
      room === 'rests' ? h('button', { type: 'button', class: 'btn btn--pri', disabled: sending, onClick: goOn }, GO_ON.label) : null,
      room === 'unheard' || room === 'held' ? null : h('button', { type: 'button', class: 'btn', disabled: sending, onClick: change }, 'Change it'),
      h('button', { type: 'button', class: 'btn', disabled: sending, onClick: undo }, room === 'unheard' ? 'Put it away' : 'Take it back'),
    ),
  ];
}

/**
 * What was typed and is not sent. Once the run is over it goes when the person puts it away.
 * @param {{ text: string, room: Exclude<Room, 'write'>, putAway: () => void }} props
 */
const Unsent = ({ text, room, putAway }) => [
  h('p', { class: 'tell__head' }, h('b', {}, 'You typed')),
  h('p', { class: 'tell__words' }, text),
  h('p', { class: 'hint', role: 'status' }, UNSENT[room]),
  room === 'over'
    ? h('div', { class: 'acts' }, h('button', { type: 'button', class: 'btn', onClick: putAway }, 'Put it away'))
    : null,
];

/**
 * The form. What waited when it was opened to change it is replaced; when the run took that meanwhile,
 * the new words are said on their own.
 * @param {TellProps & { instead: WaitingWords | null, close: (() => void) | null }} props
 */
function Write({ instead, close, ...props }) {
  const { kanban, item, run } = props;
  const form = useRef(/** @type {HTMLFormElement | null} */ (null));
  const field = useRef(/** @type {HTMLTextAreaElement | null} */ (null));
  const [text] = useState(() => startOf(filledWith(kanban.draft('tell', item.id, run.run)), instead));
  const { busy, waits, why, onSubmit } = useSending(about(props, 'tell'));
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
      class: 'reply',
      ref: form,
      onSubmit,
      onInput: () => {
        if (form.current !== null) {
          kanban.keep('tell', item.id, entriesOf(form.current), run.run);
        }
      },
    },
    h(Lock, {
      busy,
      waits,
      children: [
        h('input', { type: 'hidden', name: 'run', value: run.run }),
        h('input', { type: 'hidden', name: 'instead_of', value: instead !== null && !instead.taken ? instead.key : '' }),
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
          defaultValue: text,
          onKeyDown: (/** @type {KeyboardEvent} */ event) => {
            if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
              event.preventDefault();
              form.current?.requestSubmit();
            }
          },
        }),
      ],
    }),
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
      h('span', { class: 'hint', id: 'kb-tell-hint' }, run.standing.state === 'waiting_for_person'
        ? 'It works on that in the same pull request, once you have the run go on.'
        : 'It hears you between two pieces of its work.'),
    ),
  );
}

/**
 * What the viewer can say to the agent of their run. The focus of a form that went stays here.
 * @param {TellProps & { words: WaitingWords | null, now: Date }} props
 */
export function Tell({ words, now, ...props }) {
  const { kanban, item, run } = props;
  const { done, sending } = kanban.progress('tell', item.id, run.run);
  const undone = kanban.progress('untell', item.id, run.run).done;
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  const [, setForgotten] = useState(0);
  const [changing, setChanging] = useState(/** @type {{ words: WaitingWords, turn: number } | null} */ (null));
  // Words that came from another place are not the ones the person has read and changes.
  const isOutrun = changing !== null && words !== null && words.key !== changing.words.key;
  const isChanging = changing !== null && changing.turn === done && !isOutrun;
  const waiting = words === null ? null : { words, room: roomOfWords(run, words) };
  const room = waiting?.room ?? roomToSay(run);
  const writes = room === 'write' || (waiting !== null && room !== 'unheard' && room !== 'held' && isChanging);
  const typed = filledWith(kanban.draft('tell', item.id, run.run));
  const change = isChanging && !writes && typed.text('text') !== words?.text ? typed.text('text') : '';
  const text = change || typedBeside(typed, words);
  // A change that was begun goes on once the agent has its answer.
  const stays = change !== '' && room === 'held' ? 'asks' : room;
  const unsent = stays === 'write' || writes || text === '' ? null : { text, room: stays };
  const isSaid = !sending && words !== null && typed.text('text') === words.text;
  const seen = useRef({ turns: done + undone, writes });
  useLayoutEffect(() => {
    const { turns, writes: wrote } = seen.current;
    seen.current = { turns: done + undone, writes };
    if ((turns !== done + undone || (wrote && !writes)) && document.activeElement === document.body) {
      box.current?.focus();
    }
  }, [done, undone, writes]);
  useLayoutEffect(() => {
    if (isSaid) {
      kanban.forget('tell', item.id, run.run);
    }
  }, [isSaid]);
  useLayoutEffect(() => {
    if (isOutrun) {
      setChanging(null);
    }
  }, [isOutrun]);

  if (!writes && waiting === null && unsent === null) {
    return null;
  }
  const close = () => setChanging(null);
  const putAway = () => {
    kanban.forget('tell', item.id, run.run);
    setForgotten((times) => times + 1);
  };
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
