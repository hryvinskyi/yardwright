// @ts-check
/**
 * What the change a run published is about, as its agent told it: parsed, cut into the parts a person
 * reads, and matched with the pull request that holds it. Every text of it is plain.
 */

import { pullRequest } from './kanban-references.js';
import { count, flag, list, nullable, oneOf, record, text } from './shape.js';

/**
 * A picture of the change that the server has.
 * @typedef {object} Picture
 * @property {string} address
 * @property {number} width in pixels
 * @property {number} height
 * @property {string} commit the commit it was made of
 */

/** The words that stand in place of a picture nobody has. @typedef {{ instead: string }} Nothing */

/**
 * Something the change makes look different.
 * @typedef {object} View
 * @property {string} name what tells it from the other views of its story
 * @property {string} caption what to look at
 * @property {Picture | Nothing | null} before `null` when it is new, or was not shown before
 * @property {Picture | Nothing} after
 */

/**
 * One side of a view, as it is shown.
 * @template {Picture | Nothing} [Shows=Picture | Nothing]
 * @typedef {object} Side
 * @property {string} key what tells it from the other sides of its story
 * @property {string} title
 * @property {string} name its title with the caption of its view
 * @property {Shows} shows
 */

/**
 * @typedef {object} Story
 * @property {string} title the change in one line; empty when nobody named it
 * @property {string | null} why why it is made
 * @property {readonly string[]} changes what a person who uses the project gets, one thing each
 * @property {readonly View[]} views what it makes look different
 * @property {string | null} noViews why there is nothing to see of it
 * @property {readonly string[]} checks the names of the checks that passed, the first ones of many
 * @property {number} moreChecks how many passed beyond those named
 * @property {boolean} shared whether members other than the one who runs the work read it too
 * @property {import('./kanban-references.js').Named} pull the pull request that holds the change
 */

/**
 * What a part of a story holds, by its kind: the text to read first, a list of texts, one line, or views.
 * @typedef {{ lead: readonly string[], list: readonly string[], line: readonly string[], views: readonly View[] }} Holds
 */

/**
 * A part of a story under its name.
 * @template {keyof Holds} [Kind=keyof Holds]
 * @typedef {{ [K in Kind]: { name: string, kind: K, holds: Holds[K] } }[Kind]} Part
 */

/** What is said in place of a picture that the story names and the server does not have, by why. */
const LACKING = Object.freeze({
  awaited: 'It has not come from the machine yet',
  no_room: 'The server had no room for it',
  old: 'It is no longer kept',
});

const LACKS = /** @type {(keyof typeof LACKING)[]} */ (Object.keys(LACKING));

/** @type {import('./shape.js').Parse<Picture | Nothing>} */
const picture = (value, path) => {
  const raw = record(value, path);
  return raw.missing === undefined
    ? {
      address: text(raw.address, `${path}.address`),
      width: count(raw.width, `${path}.width`),
      height: count(raw.height, `${path}.height`),
      commit: text(raw.commit, `${path}.commit`),
    }
    : { instead: LACKING[oneOf(LACKS)(raw.missing, `${path}.missing`)] };
};

/** @type {import('./shape.js').Parse<Picture | Nothing>} */
const pictureOrReason = (value, path) => {
  const { reason } = record(value, path);
  return reason === undefined ? picture(value, path) : { instead: text(reason, `${path}.reason`) };
};

/** @type {import('./shape.js').Parse<View>} */
const view = (value, path) => {
  const raw = record(value, path);
  return {
    name: text(raw.name, `${path}.name`),
    caption: text(raw.caption, `${path}.caption`),
    before: nullable(picture)(raw.before, `${path}.before`),
    after: pictureOrReason(raw.after, `${path}.after`),
  };
};

/** @type {import('./shape.js').Parse<Story>} */
export const story = (value, path) => {
  const raw = record(value, path);
  return {
    title: text(raw.title, `${path}.title`),
    why: nullable(text)(raw.why, `${path}.why`),
    changes: list(text)(raw.changes, `${path}.changes`),
    views: nullable(list(view))(raw.views, `${path}.views`) ?? [],
    noViews: nullable(text)(raw.no_views, `${path}.no_views`),
    checks: list(text)(raw.checks, `${path}.checks`),
    moreChecks: count(raw.more_checks, `${path}.more_checks`),
    shared: flag(raw.shared, `${path}.shared`),
    pull: pullRequest(raw.pull, `${path}.pull`),
  };
};

/**
 * What the story tells, in the order it is read. A part that would say nothing is not there.
 * @param {Story} told
 * @returns {readonly Part[]}
 */
export function tells({ why, changes, views, noViews, checks, moreChecks }) {
  const named = checks.join(', ');
  /** @type {readonly Part[]} */
  const parts = [
    { name: 'Why', kind: 'lead', holds: why === null ? [] : [why] },
    { name: 'What changed', kind: 'list', holds: changes },
    views.length === 0
      ? { name: 'How it looks', kind: 'line', holds: noViews === null ? [] : [noViews] }
      : { name: 'How it looks', kind: 'views', holds: views },
    { name: 'Checked', kind: 'line', holds: checks.length === 0 ? [] : [moreChecks === 0 ? named : `${named} and ${moreChecks} more`] },
  ];
  return parts.filter(({ holds }) => holds.length > 0);
}

/**
 * The sides a view is shown with, the one before the change first when there is one.
 * @param {View} view
 * @returns {readonly Side[]}
 */
export function sidesOf({ name, caption, before, after }) {
  const second = { key: `${name}-after`, title: 'After', name: `After: ${caption}`, shows: after };
  return before === null ? [second] : [{ key: `${name}-before`, title: 'Before', name: `Before: ${caption}`, shows: before }, second];
}

/** @param {Side} side @returns {side is Side<Picture>} */
const isPicture = (side) => 'address' in side.shows;

/**
 * The pictures of these views that are there, in the order they are shown.
 * @param {readonly View[]} views
 * @returns {readonly Side<Picture>[]}
 */
export const picturesOf = (views) => views.flatMap(sidesOf).filter(isPicture);

/**
 * The story an item is told by: that of the run started last among those whose story the reader is
 * told.
 * @param {readonly { story: Story | null }[]} runs the one started last first
 * @returns {Story | null}
 */
export const newestStory = (runs) => runs.find((run) => run.story !== null)?.story ?? null;

/**
 * Where the pull request of a story stands, in the words of the item's own list; `null` when the item
 * does not list it.
 * @param {Story} told
 * @param {import('./kanban-item.js').Item['pullRequests']} pullRequests
 * @returns {string | null}
 */
export const pullState = ({ pull }, pullRequests) => pullRequests.find(({ pr }) => pr.title === pull.title)?.state ?? null;
