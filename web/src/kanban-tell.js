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

import { SendButton } from './connection-view.js';
import { BACK_BECOMES, whenBack } from './kanban-back-words.js';
import { ToRun } from './kanban-claim-agents.js';
import { WishLine, WordPictures } from './kanban-entry-view.js';
import { filledWith } from './kanban-filled.js';
import { sendAtOnce } from './kanban-form-sending.js';
import { Formatted, When } from './kanban-parts.js';
import { GO_ON } from './kanban-moves.js';
import { wordPicturePath } from './kanban-paths.js';
import { putOffWords } from './kanban-put-off.js';
import { isDriven } from './kanban-runs.js';
import { standOf } from './kanban-tell-change.js';
import { Write, about } from './kanban-tell-form.js';
import { BackLine } from './kanban-went-back-view.js';
import { isKeptFromOldYw, isTooLate, oldYwText } from './kanban-words.js';
import { UPDATE } from './machine-form-view.js';
import { h, useLayoutEffect, useMemo, useRef, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-steps.js').WaitingWords} WaitingWords */
/** @typedef {import('./kanban-tell-form.js').TellProps} TellProps */
/** @typedef {import('./kanban-words.js').RoomOfWords} RoomOfWords */

/** What becomes of the words. @type {Readonly<Record<RoomOfWords, string>>} */
const BECOMES = Object.freeze({
  waits: tr('The agent hears it when it is done with what it does now.'),
  held: tr('The agent asked you something. It hears this once it has your answer.'),
  rests: tr('The agent hears it once you have the run go on.'),
  taken: tr('The agent is given it now.'),
  unheard: tr('The run ended before its agent heard this.'),
  gone: tr('The run has no claim on the item any more, so its agent does not hear this.'),
});

/** What becomes of a request for a review. @type {Readonly<Record<RoomOfWords, string>>} */
const REVIEW_BECOMES = Object.freeze({
  waits: tr('The reviewer looks once the pull request waits for you again.'),
  held: tr('The agent asked you something. The reviewer looks once the pull request waits for you again.'),
  rests: tr('The reviewer looks once you have the run go on.'),
  taken: tr('The reviewer is asked now.'),
  unheard: tr('The run ended before a reviewer looked.'),
  gone: tr('The run has no claim on the item any more, so no reviewer looks.'),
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
  agent: { did: tr('You said'), becomes: (room) => BECOMES[room] },
  reviewer: { did: tr('You asked for a review'), becomes: (room) => REVIEW_BECOMES[room] },
  back: { did: tr('You asked to go back'), becomes: (room, when) => BACK_BECOMES[room](when) },
});

/** What brings the yw of a run one that takes all that goes with words. @type {import('./kanban-start.js').Remedy} */
const TO_UPDATE = Object.freeze({ words: tr('This updates it:'), command: UPDATE });

/** The forms whose button goes once they are sent. @type {ReadonlySet<import('./kanban-requests.js').Ask | undefined>} */
const FROM_HERE = new Set(/** @type {const} */ (['ask-review', 'go-back']));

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
      isReview || isTooLate(room) || room === 'held' ? null : h('button', { type: 'button', class: 'btn', disabled: sending, onClick: change }, tr('Change it')),
      h(SendButton, { type: 'button', class: 'btn', disabled: sending, onClick: undo }, isTooLate(room) ? tr('Put it away') : tr('Take it back')),
    ),
  ];
}

/**
 * What was typed and is not sent, with the names of the pictures chosen for it and what is asked for with it.
 * Once its agent will never hear it, it goes when the person puts it away.
 * @param {import('./kanban-tell-change.js').Unsent & { putAway: (() => void) | null }} props
 */
const Unsent = ({ text, wish, pictures, why, putAway }) => [
  h('p', { class: 'tell__head' }, h('b', {}, tr('You typed'))),
  text === '' ? null : h('p', { class: 'tell__words' }, text),
  pictures.length === 0
    ? null
    : h('ul', { class: 'tell__chosen', 'aria-label': tr('Pictures you chose') }, pictures.map(({ key, name }) => h('li', { key }, name))),
  h(WishLine, { asked: { wish, forReviewer: null, back: null }, class: 'tell__chosen' }),
  h('p', { class: 'hint', role: 'status' }, why),
  putAway === null ? null : h('div', { class: 'acts' }, h('button', { type: 'button', class: 'btn', onClick: putAway }, tr('Put it away'))),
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
  const [changing, setChanging] = useState(/** @type {import('./kanban-tell-change.js').Changing | null} */ (null));
  const { room, waiting, own, writes, isChanging, goesOn, isSaid, unsent, canPutAway } = standOf({
    run,
    claim,
    words,
    typed: filledWith(kanban.draft('tell', item.id, run.run)),
    files: kanban.attaching('tell', item.id, run.run).choice.files,
    gone: kanban.filesGone('tell', item.id, run.run),
    changing,
    turn: done,
    isSending: sending,
  });
  const seen = useRef({ turns: done + undone, writes, isAsking });
  useLayoutEffect(() => {
    const { turns, writes: wrote, isAsking: asked } = seen.current;
    seen.current = { turns: done + undone, writes, isAsking };
    if ((turns !== done + undone || (wrote && !writes) || (asked && !isAsking)) && document.activeElement === document.body) {
      box.current?.focus();
    }
  }, [done, undone, writes, isAsking]);
  useLayoutEffect(() => {
    if (isSaid) {
      kanban.forget('tell', item.id, run.run);
    }
  }, [isSaid]);
  // The change is remembered as it goes on, so that it ends for good once others came in its place.
  useLayoutEffect(() => {
    setChanging(goesOn);
  });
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
  const putAway = canPutAway ? () => {
    kanban.forget('tell', item.id, run.run);
    setForgotten((times) => times + 1);
  } : null;
  return h(
    'div',
    { class: 'tell', ref: box, tabIndex: -1, role: 'group', 'aria-label': tr('Tell the agent') },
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
