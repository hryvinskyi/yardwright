// @ts-check
/**
 * Saying something to the agent of a run while it works: under its steps stands the form for it, or what was
 * said and is not heard yet, which can be changed or taken back until the run asks for it. The run asks
 * between two pieces of its work, and once its pull request waits for people, when the viewer has it go
 * on; from then on the words are among its steps. Pictures go with the words, and so does what the person
 * asks for: that another agent goes on, or that it does in a new session. What is typed and not sent stays
 * in sight when the form goes, as it does when words come from another place.
 */

import { ToRun } from './kanban-claim-agents.js';
import { WishLine, WordPictures } from './kanban-entry-view.js';
import { filledWith } from './kanban-filled.js';
import { sendAtOnce } from './kanban-form-sending.js';
import { Formatted, When } from './kanban-parts.js';
import { GO_ON } from './kanban-moves.js';
import { wordPicturePath } from './kanban-paths.js';
import { isDriven } from './kanban-runs.js';
import { Write, about } from './kanban-tell-form.js';
import { putOffWords, wishIn } from './kanban-tell-wish.js';
import {
  chosenFor, isChangeOf, isKeptFromOldYw, isSaid, isTooLate, notAmong, oldYwText, roomOfWords, roomToSay, typedBeside,
} from './kanban-words.js';
import { UPDATE } from './machine-form-view.js';
import { h, useLayoutEffect, useMemo, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-steps.js').WaitingWords} WaitingWords */
/** @typedef {import('./kanban-tell-form.js').TellProps} TellProps */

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

/** What brings the yw of a run one that takes all that goes with words. @type {import('./kanban-start.js').Remedy} */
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
 * What was said and is not heard yet.
 * @param {TellProps & { words: WaitingWords, room: RoomOfWords, tended: import('./kanban-runs.js').Tended, change: () => void, now: Date }} props
 */
function Waiting({ words, room, tended, change, now, ...props }) {
  const { sending } = props.kanban.progress('untell', props.item.id, props.run.run);
  const undo = () => sendAtOnce(about(props, 'untell'), [['run', props.run.run], ['key', words.key]]);
  const goOn = () => props.kanban.ask('resume', props.item.id, props.run.run);
  const said = useMemo(() => [{ text: words.text, link: null }], [words.text]);
  return [
    h('p', { class: 'tell__head' }, h('b', {}, 'You said'), h('span', { class: 'entry__at' }, h(When, { at: words.saidAt, now }))),
    h(Formatted, { text: said, open: props.kanban.open, class: 'tell__words' }),
    h(WordPictures, { pictures: words.pictures, at: (key) => wordPicturePath(props.run.run, key) }),
    h(WishLine, { wish: words.wish, class: 'tell__chosen' }),
    isKeptFromOldYw(room, words)
      ? h(
        'p',
        { class: 'hint', role: 'status' },
        oldYwText(words, room, { key: props.run.run, isDriven: isDriven(props.run.standing, tended) }),
        h(ToRun, { remedy: TO_UPDATE }),
      )
      : h('p', { class: 'hint', role: 'status' }, putOffWords(props.run.wishes?.putOff ?? null, words, room) ?? BECOMES[room]),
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
 * What was typed and is not sent, with the names of the pictures chosen for it and what is asked for with it.
 * Once its agent will never hear it, it goes when the person puts it away.
 * @param {{ text: string, wish: import('./kanban-wishes.js').Wish, pictures: readonly { key: string, name: string }[], room: Exclude<Room, 'write'>, putAway: (() => void) | null }} props
 */
const Unsent = ({ text, wish, pictures, room, putAway }) => [
  h('p', { class: 'tell__head' }, h('b', {}, 'You typed')),
  text === '' ? null : h('p', { class: 'tell__words' }, text),
  pictures.length === 0
    ? null
    : h('ul', { class: 'tell__chosen', 'aria-label': 'Pictures you chose' }, pictures.map(({ key, name }) => h('li', { key }, name))),
  h(WishLine, { wish, class: 'tell__chosen' }),
  h('p', { class: 'hint', role: 'status' }, UNSENT[room]),
  putAway === null ? null : h('div', { class: 'acts' }, h('button', { type: 'button', class: 'btn', onClick: putAway }, 'Put it away')),
];

/**
 * What the viewer can say to the agent of their run. The focus of a form that went stays here.
 * @param {TellProps & import('./kanban-tell-form.js').Asking & {
 *   words: WaitingWords | null, claim: import('./kanban-whose.js').RunClaim, tended: import('./kanban-runs.js').Tended, now: Date,
 * }} props
 */
export function Tell({ words, claim, tended, now, control, advised, ...props }) {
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
  const unsent = stays === 'write' || writes || (text === '' && pictures.length === 0) ? null : { text, wish: wishIn(typed), pictures, room: stays };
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
      ? h(Write, { key: `write ${done}`, ...props, control, advised, instead: isChanging ? words : null, close: isChanging ? close : null })
      : [
        waiting === null ? null : h(Waiting, { key: waiting.words.key, ...props, ...waiting, tended, change: () => setChanging({ words: waiting.words, turn: done }), now }),
        unsent === null ? null : h(Unsent, { key: 'unsent', ...unsent, putAway }),
      ],
  );
}
