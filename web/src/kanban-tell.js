// @ts-check
/**
 * Saying something to the agent of a run while it works: under its steps stands the form for it, or what was
 * said and is not heard yet, which can be changed or taken back until the run asks for it. The run asks
 * between two pieces of its work, and once its pull request waits for people, when the viewer has it go
 * on; from then on the words are among its steps. Pictures go with the words, and so does what the person
 * asks for: that another agent goes on, or that it does in a new session. While the pull request waits, a
 * reviewer can be asked to look at it; that request waits in the place of the words. What is typed and not
 * sent stays in sight when the form goes, as it does when words come from another place.
 */

import { BACK_BECOMES, whenBack } from './kanban-back-words.js';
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
import { BackLine } from './kanban-went-back-view.js';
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

/** What becomes of a request for a review. @type {Readonly<Record<RoomOfWords, string>>} */
const REVIEW_BECOMES = Object.freeze({
  waits: 'The reviewer looks once the pull request waits for you again.',
  held: 'The agent asked you something. The reviewer looks once the pull request waits for you again.',
  rests: 'The reviewer looks once you have the run go on.',
  taken: 'The reviewer is asked now.',
  unheard: 'The run ended before a reviewer looked.',
  gone: 'The run has no claim on the item any more, so no reviewer looks.',
});

/** Whom words are for: the agent, a reviewer, or the run that is to go back first. @typedef {'agent' | 'reviewer' | 'back'} Whom */

/** @param {WaitingWords} words @returns {Whom} */
function whomFor({ forReviewer, back }) {
  if (back !== null) {
    return 'back';
  }
  return forReviewer === null ? 'agent' : 'reviewer';
}

/**
 * What is said of words, by whom they are for: what the person did by them, and what becomes of them.
 * @type {Readonly<Record<Whom, { did: string, becomes: (room: RoomOfWords, when: ReturnType<typeof whenBack>) => string }>>}
 */
const SAID = Object.freeze({
  agent: { did: 'You said', becomes: (room) => BECOMES[room] },
  reviewer: { did: 'You asked for a review', becomes: (room) => REVIEW_BECOMES[room] },
  back: { did: 'You asked to go back', becomes: (room, when) => BACK_BECOMES[room](when) },
});

/** What brings the yw of a run one that takes all that goes with words. @type {import('./kanban-start.js').Remedy} */
const TO_UPDATE = Object.freeze({ words: 'This updates it:', command: UPDATE });

/** The forms whose button goes once they are sent. @type {ReadonlySet<import('./kanban-requests.js').Ask | undefined>} */
const FROM_HERE = new Set(/** @type {const} */ (['ask-review', 'go-back']));

/** Why what was typed is not sent while a request for a review waits. */
const UNSENT_BESIDE_REVIEW = 'This is not sent. It is back in the form once the reviewer has looked, or when you take the request back.';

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
 * What was said and is not heard yet, or a review that was asked for and is not begun. That is not changed:
 * it is taken back, and another one is asked for. The words the run goes back with are changed, and where it
 * goes back to is not.
 * @param {TellProps & {
 *   words: WaitingWords, room: RoomOfWords, tended: import('./kanban-runs.js').Tended,
 *   steps: readonly import('./kanban-steps.js').Step[], change: () => void, now: Date,
 * }} props
 */
function Waiting({ words, room, tended, steps, change, now, ...props }) {
  const { sending } = props.kanban.progress('untell', props.item.id, props.run.run);
  const whom = whomFor(words);
  const isReview = whom === 'reviewer';
  const undo = () => sendAtOnce(about(props, 'untell'), [['run', props.run.run], ['key', words.key], ['to', whom]]);
  const goOn = () => props.kanban.ask('resume', props.item.id, props.run.run);
  const said = useMemo(() => [{ text: words.text, link: null }], [words.text]);
  return [
    h('p', { class: 'tell__head' }, h('b', {}, SAID[whom].did), h('span', { class: 'entry__at' }, h(When, { at: words.saidAt, now }))),
    h(Formatted, { text: said, open: props.kanban.open, class: 'tell__words' }),
    h(WordPictures, { pictures: words.pictures, at: (key) => wordPicturePath(props.run.run, key) }),
    words.back === null
      ? h(WishLine, { asked: words, class: 'tell__chosen' })
      : h(BackLine, { back: words.back, run: props.run, steps, now }),
    isKeptFromOldYw(room, words)
      ? h(
        'p',
        { class: 'hint', role: 'status' },
        oldYwText(words, room, { key: props.run.run, isDriven: isDriven(props.run.standing, tended) }),
        h(ToRun, { remedy: TO_UPDATE }),
      )
      : h('p', { class: 'hint', role: 'status' }, putOffWords(props.run.wishes?.putOff ?? null, words, room, props.run.run) ?? SAID[whom].becomes(room, whenBack(props.run, tended))),
    room === 'taken' ? null : h(
      'div',
      { class: 'acts' },
      room === 'rests' ? h('button', { type: 'button', class: 'btn btn--pri', disabled: sending, onClick: goOn }, GO_ON.label) : null,
      isReview || isTooLate(room) || room === 'held' ? null : h('button', { type: 'button', class: 'btn', disabled: sending, onClick: change }, 'Change it'),
      h('button', { type: 'button', class: 'btn', disabled: sending, onClick: undo }, isTooLate(room) ? 'Put it away' : 'Take it back'),
    ),
  ];
}

/**
 * What was typed and is not sent, with the names of the pictures chosen for it and what is asked for with it.
 * Once its agent will never hear it, it goes when the person puts it away.
 * @param {{ text: string, wish: import('./kanban-wishes.js').Wish, pictures: readonly { key: string, name: string }[], why: string, putAway: (() => void) | null }} props
 */
const Unsent = ({ text, wish, pictures, why, putAway }) => [
  h('p', { class: 'tell__head' }, h('b', {}, 'You typed')),
  text === '' ? null : h('p', { class: 'tell__words' }, text),
  pictures.length === 0
    ? null
    : h('ul', { class: 'tell__chosen', 'aria-label': 'Pictures you chose' }, pictures.map(({ key, name }) => h('li', { key }, name))),
  h(WishLine, { asked: { wish, forReviewer: null, back: null }, class: 'tell__chosen' }),
  h('p', { class: 'hint', role: 'status' }, why),
  putAway === null ? null : h('div', { class: 'acts' }, h('button', { type: 'button', class: 'btn', onClick: putAway }, 'Put it away')),
];

/**
 * What the viewer can say to the agent of their run. The focus of a form that went stays here, and so does
 * that of a dialog whose button went with it.
 * @param {TellProps & import('./kanban-tell-form.js').Asking & import('./kanban-tell-form.js').Handing & {
 *   words: WaitingWords | null, claim: import('./kanban-whose.js').RunClaim, tended: import('./kanban-runs.js').Tended,
 *   review: import('./kanban-review-request.js').ReviewAsk | null, askReview: () => void,
 *   goingBack: import('./kanban-back.js').BackAsk | null, steps: readonly import('./kanban-steps.js').Step[], now: Date,
 *   offerActions: import('./command-offer.js').FieldCommands['offer'],
 * }} props `review` is whether `askReview` can be called now, `goingBack` whether the run can go back, and
 *   `steps` those that are read
 */
export function Tell({ words, claim, tended, now, control, advised, review, askReview, goingBack, steps, offerActions, handed, onTaken, ...props }) {
  const { kanban, item, run } = props;
  const { done, sending } = kanban.progress('tell', item.id, run.run);
  const undone = kanban.progress('untell', item.id, run.run).done;
  const isAsking = FROM_HERE.has(kanban.state().asked?.ask);
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  const [, setForgotten] = useState(0);
  const [changing, setChanging] = useState(/** @type {{ words: WaitingWords, turn: number } | null} */ (null));
  // What stands in the form goes to the agent, so a request for a review has nothing of it.
  const own = words?.forReviewer === null ? words : null;
  // Words that came from another place are not the ones the person has read and changes.
  const isOutrun = changing !== null && words !== null && words.key !== changing.words.key;
  const isChanging = changing !== null && changing.turn === done && !isOutrun;
  const waiting = words === null ? null : { words, room: roomOfWords(run, words, claim) };
  const room = waiting?.room ?? roomToSay(run, claim);
  const writes = room === 'write' || (waiting !== null && !isTooLate(room) && room !== 'held' && isChanging);
  const typed = filledWith(kanban.draft('tell', item.id, run.run));
  const { files } = kanban.attaching('tell', item.id, run.run).choice;
  const chosen = chosenFor(typed, files, kanban.filesGone('tell', item.id, run.run), own);
  const isChange = isChanging && !writes && (words === null || (own !== null && isChangeOf(typed, chosen, own)));
  const text = isChange ? typed.text('text') : typedBeside(typed, own);
  const pictures = notAmong(files, own);
  // A change that was begun goes on once the agent has its answer.
  const stays = isChange && room === 'held' ? 'asks' : room;
  const unsent = stays === 'write' || writes || (text === '' && pictures.length === 0) ? null : {
    text, wish: wishIn(typed), pictures, why: own === null && words !== null && !isTooLate(room) ? UNSENT_BESIDE_REVIEW : UNSENT[stays],
  };
  const isThere = !sending && own !== null && isSaid(typed, chosen, own);
  const seen = useRef({ turns: done + undone, writes, isAsking });
  useLayoutEffect(() => {
    const { turns, writes: wrote, isAsking: asked } = seen.current;
    seen.current = { turns: done + undone, writes, isAsking };
    if ((turns !== done + undone || (wrote && !writes) || (asked && !isAsking)) && document.activeElement === document.body) {
      box.current?.focus();
    }
  }, [done, undone, writes, isAsking]);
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
  const isLeft = own !== null && !isChanging && !sending && isChangeOf(typed, chosen, own);
  useLayoutEffect(() => {
    if (isLeft) {
      setChanging({ words: own, turn: done });
    }
  }, [isLeft]);
  // What is handed over is added to the words that rest, and goes nowhere when neither they nor new ones can
  // be written any more.
  useLayoutEffect(() => {
    if (handed !== null && !writes) {
      if (own !== null && room === 'rests') {
        setChanging({ words: own, turn: done });
      } else {
        onTaken();
      }
    }
  }, [handed]);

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
      ? h(Write, { key: `write ${done}`, ...props, control, advised, handed, onTaken, askReview: review?.kind === 'can' ? askReview : null, back: goingBack, steps, now, offerActions, instead: isChanging ? words : null, close: isChanging ? close : null })
      : [
        waiting === null ? null : h(Waiting, { key: waiting.words.key, ...props, ...waiting, tended, steps, change: () => setChanging({ words: waiting.words, turn: done }), now }),
        unsent === null ? null : h(Unsent, { key: 'unsent', ...unsent, putAway }),
      ],
    review?.kind === 'later' ? h('p', { class: 'hint' }, review.why) : null,
    goingBack?.kind === 'later' ? h('p', { class: 'hint' }, goingBack.why) : null,
  );
}
