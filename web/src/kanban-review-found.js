// @ts-check
/**
 * What a reviewer decided and found, as an entry of a session: each finding under its file and line. The
 * words of a finding are shown as they are, since they may quote the code they are about.
 */

import { Box, FileName, cutText } from './kanban-entry-parts.js';
import { reviewWords } from './kanban-entry-words.js';
import { h } from './preact.js';

/** @typedef {import('./kanban-entry-parts.js').FileWays} FileWays */

/** @param {{ finding: import('./kanban-steps.js').Finding, drawing: FileWays }} props */
const Found = ({ finding: { path, line, text }, drawing }) => h(
  'li',
  {},
  h('p', { class: 'found__where' }, h(FileName, { path, drawing }), h('span', { class: 'mono' }, `:${line}`)),
  h(
    'p',
    { class: 'found__text' },
    text.leftOut === 0 ? text.start.trimEnd() : [text.start, h('span', { class: 'cut' }, cutText(text.leftOut)), text.end.trimEnd()],
  ),
);

/** @param {{ at: Date, review: import('./kanban-steps.js').Review, drawing: FileWays & { now: Date } }} props */
export function ReviewFound({ at, review, drawing }) {
  const { decided, missing } = reviewWords(review);
  return h(Box, {
    name: 'Review',
    at,
    now: drawing.now,
    children: [
      h('p', {}, decided),
      review.findings.length === 0 ? null : h('ul', { class: 'found' }, review.findings.map((finding, place) => h(Found, { key: place, finding, drawing }))),
      missing === null ? null : h('p', { class: 'hint' }, missing),
    ],
  });
}
