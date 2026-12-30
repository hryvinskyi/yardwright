// @ts-check
/**
 * What the reviewers of a run's pull request said at its lines on the tracker, as the server answers
 * it (`GET /ui/api/runs/{run}/reviewers`), parsed, and the words an agent is told of it in. Pure: nothing
 * here reads or draws.
 */

import { ContractError, count, flag, instant, list, nullable, oneOf, record, text } from './shape.js';
import { tr } from './translate.js';

/**
 * A comment of a conversation.
 * @typedef {object} Comment
 * @property {string | null} author their name on the tracker; `null` when the account is gone
 * @property {string} text
 * @property {boolean} cut whether the tracker has more of it
 * @property {Date} at
 * @property {string} url its address on the tracker
 */

/**
 * A conversation at a line.
 * @typedef {object} Talk
 * @property {string} path
 * @property {import('./kanban-line-places.js').Side} side
 * @property {number | null} line `null` for one about the whole file
 * @property {string} quote the text of the line when the conversation began
 * @property {boolean} settled
 * @property {readonly Comment[]} comments
 */

/**
 * What there is of the reviewers: there is no open pull request, yw does not read it, the tracker did
 * not answer, or what they said.
 * @typedef {object} Reviewers
 * @property {'no_pull' | 'not_read' | 'unanswered' | 'said'} status
 * @property {string | null} pull
 * @property {readonly Talk[]} talks
 * @property {boolean} more whether the tracker has others
 */

/** @type {import('./shape.js').Parse<string>} */
const address = (value, path) => {
  const url = text(value, path);
  if (!/^https?:\/\//i.test(url)) {
    throw new ContractError(path, 'a web address');
  }
  return url;
};

/** @type {import('./shape.js').Parse<Comment>} */
const comment = (value, path) => {
  const raw = record(value, path);
  return {
    author: nullable(text)(raw.author, `${path}.author`),
    text: text(raw.text, `${path}.text`),
    cut: flag(raw.cut, `${path}.cut`),
    at: instant(raw.at, `${path}.at`),
    url: address(raw.url, `${path}.url`),
  };
};

/** @type {import('./shape.js').Parse<Talk>} */
const talk = (value, path) => {
  const raw = record(value, path);
  return {
    path: text(raw.path, `${path}.path`),
    side: oneOf(/** @type {const} */ (['old', 'now']))(raw.side, `${path}.side`),
    line: nullable(count)(raw.line, `${path}.line`),
    quote: text(raw.quote, `${path}.quote`),
    settled: flag(raw.settled, `${path}.settled`),
    comments: list(comment)(raw.comments, `${path}.comments`),
  };
};

/**
 * @param {unknown} body the parsed JSON
 * @returns {Reviewers}
 * @throws {ContractError} when the answer is not of that shape
 */
export function parseReviewers(body) {
  const raw = record(body, '$');
  return {
    status: oneOf(/** @type {const} */ (['no_pull', 'not_read', 'unanswered', 'said']))(raw.status, '$.status'),
    pull: nullable(text)(raw.pr, '$.pr'),
    talks: list(talk)(raw.talks, '$.talks'),
    more: flag(raw.more, '$.more'),
  };
}

/** Who wrote a comment, in words. @param {Comment} comment */
export const writerOf = ({ author }) => author ?? tr('somebody whose account is gone');

/** A conversation as the agent is told of it, with its address. @param {Talk} talk */
export const toldOf = ({ comments }) => [
  ...comments.map((one) => `${one.author ?? 'somebody whose account is gone'} wrote in the review: ${one.text.trim()}${one.cut ? '…' : ''}`),
  ...comments.slice(0, 1).map(({ url }) => url),
].join('\n');
