// @ts-check
/**
 * What a reviewer decided and found, as an entry of a session: each finding under its file and line, with a
 * box to choose it for the agent while that can hear it; or why a review that was asked for decided nothing.
 * The words of a finding are shown as they are, since they may quote the code they are about.
 */

import { Box, FileName } from './kanban-entry-parts.js';
import { REQUESTED, cutText, noReviewWords, reviewTitle, reviewWords } from './kanban-entry-words.js';
import { FindingTick } from './kanban-findings-view.js';
import { reviewerWords } from './kanban-wishes.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-entry-parts.js').FileWays} FileWays */
/** @typedef {import('./kanban-wishes.js').ReviewWish} ReviewWish */

/**
 * What an entry of a review is drawn with.
 * @typedef {FileWays & {
 *   now: Date,
 *   picks: import('./kanban-findings-view.js').Picks | null,
 *   askReview: (() => void) | null,
 * }} ReviewDrawing `picks` is `null` while no finding can go to the agent, and `askReview` while no review
 *   can be asked for
 */

/** @param {{ one: import('./kanban-findings.js').Picked, drawing: ReviewDrawing }} props */
function Found({ one, drawing }) {
  const { path, line, text } = one.finding;
  const words = `kb-found-${one.seq}-${one.place}`;
  return h(
    'li',
    {},
    h(
      'div',
      { class: 'found__where' },
      drawing.picks === null ? null : h(FindingTick, { one, picks: drawing.picks, describedBy: words }),
      h('span', {}, h(FileName, { path, drawing }), h('span', { class: 'mono' }, `:${line}`)),
    ),
    h(
      'p',
      { class: 'found__text', id: words },
      text.leftOut === 0 ? text.start.trimEnd() : [text.start, h('span', { class: 'cut' }, cutText(text.leftOut)), text.end.trimEnd()],
    ),
  );
}

/** Whom the person asked, when that is known. @param {{ asked: ReviewWish | null }} props */
const Who = ({ asked }) => (asked === null ? null : h('p', { class: 'hint' }, reviewerWords(asked)));

/** @param {{ seq: number, at: Date, review: import('./kanban-steps.js').Review, asked: ReviewWish | null, drawing: ReviewDrawing }} props */
export function ReviewFound({ seq, at, review, asked, drawing }) {
  const { decided, missing } = reviewWords(review);
  const { name, more } = reviewTitle(review.onRequest);
  return h(Box, {
    name,
    at,
    now: drawing.now,
    children: [
      h(Who, { asked }),
      h('p', {}, decided),
      more === null ? null : h('p', { class: 'hint' }, more),
      review.findings.length === 0
        ? null
        : h('ul', { class: 'found' }, review.findings.map((finding, place) => h(Found, { key: place, one: { seq, place, finding }, drawing }))),
      missing === null ? null : h('p', { class: 'hint' }, missing),
    ],
  });
}

/**
 * A review that was asked for and decided nothing.
 * @param {{ at: Date, why: import('./kanban-steps.js').WhyNotReviewed, asked: ReviewWish | null, drawing: ReviewDrawing }} props
 */
export const NotReviewed = ({ at, why, asked, drawing: { now, askReview } }) => h(Box, {
  name: REQUESTED,
  at,
  now,
  children: [
    h(Who, { asked }),
    h('p', {}, noReviewWords(why)),
    askReview === null ? null : h('button', { type: 'button', class: 'btn', onClick: askReview }, tr('Ask again…')),
  ],
});
