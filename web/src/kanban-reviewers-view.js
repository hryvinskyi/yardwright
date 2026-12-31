// @ts-check
/**
 * What reviewers said at the lines a run changed: each conversation at its line, and a line above the
 * files that says how much there is, or why there is nothing.
 */

import { Outside, When } from './kanban-parts.js';
import { writerOf } from './kanban-reviewers.js';
import { h } from './preact.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-reviewers.js').Talk} Talk */
/** @typedef {import('./kanban-reviewers.js').Reviewers} Reviewers */

/** The conversations that are not settled. @param {readonly Talk[]} talks */
export const unsettled = (talks) => talks.filter(({ settled }) => !settled);

/** What tells a conversation from the others. @param {Talk} talk */
export const talkKey = ({ path, side, line, comments }) => comments[0]?.url ?? `${path} ${side} ${line}`;

/**
 * A conversation. A settled one is folded until somebody opens it.
 * @param {{ talk: Talk, now: Date, where?: string, add: (() => void) | null }} props `where` names its
 *   line when that is not in sight, and `add` puts it among the person's remarks
 */
export const TalkView = ({ talk: { settled, comments, quote }, now, where = '', add }) => h(
  'details',
  { class: 'review-talk', open: !settled },
  h(
    'summary',
    {},
    h('b', {}, settled ? tr('Settled in the review') : tr('In the review')),
    h('span', { class: 'faint' }, ` · ${trCount('1 comment', '{count} comments', comments.length)}`),
    where === '' ? null : h('span', { class: 'faint' }, ` · ${where}`, quote.trim() === '' ? null : [': ', h('code', {}, quote.trim())]),
  ),
  comments.map((comment) => h(
    'div',
    { key: comment.url, class: 'review-talk__said' },
    h('p', { class: 'review-talk__who' }, h('b', {}, writerOf(comment)), ' ', h('span', { class: 'faint' }, h(When, { at: comment.at, now })), ' ', h(Outside, { out: { href: comment.url, name: tr('the tracker') }, title: tr('The comment of {name}', { name: writerOf(comment) }) })),
    h('p', { class: 'review-talk__text' }, comment.text, comment.cut ? tr('… The rest is on the tracker.') : ''),
  )),
  add === null ? null : h('div', { class: 'acts' }, h('button', { type: 'button', class: 'mini', onClick: add }, tr('Add to the remarks'))),
);

/** What there is of the reviewers, in words. @param {Reviewers} reviewers */
function wordsOf({ status, pull: named, talks, more }) {
  const pull = named ?? '';
  if (status === 'not_read') {
    return tr('What reviewers say on {pull} is not shown: yw does not read that pull request.', { pull });
  }
  if (status === 'unanswered') {
    return tr('What reviewers say on {pull} is not shown: the tracker did not answer.', { pull });
  }
  const open = unsettled(talks).length;
  const settled = talks.length - open;
  const all = talks.length === 0
    ? tr('Reviewers said nothing at the lines of {pull}.', { pull })
    : settled === 0
      ? trCount('Reviewers of {pull}: 1 conversation open.', 'Reviewers of {pull}: {count} conversations open.', open, { pull })
      : trCount('Reviewers of {pull}: 1 conversation open, {settled} settled.', 'Reviewers of {pull}: {count} conversations open, {settled} settled.', open, { pull, settled });
  return more ? `${all} ${tr('There is more on the tracker.')}` : all;
}

/**
 * How much reviewers said, or why nothing of it is shown. Nothing without a pull request.
 * @param {{ reviewers: import('./kanban-changes-feed.js').Latest<Reviewers>, again: () => void }} props
 */
export function ReviewersLine({ reviewers: { status, value }, again }) {
  if (status === 'failed') {
    return h('p', { class: 'reviewers', role: 'status' }, tr('What reviewers said could not be read.'), ' ', h('button', { type: 'button', class: 'mini', onClick: again }, tr('Read it again')));
  }
  if (value === null || value.status === 'no_pull') {
    return null;
  }
  return h(
    'p',
    { class: 'reviewers', role: 'status' },
    wordsOf(value),
    ' ',
    value.status === 'not_read' ? null : h('button', { type: 'button', class: 'mini', disabled: status === 'reading', onClick: again }, status === 'reading' ? tr('Reading…') : tr('Read again')),
  );
}
