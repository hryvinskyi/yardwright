// @ts-check
/**
 * Where a person can remark on the story of a run, and where the remarks they did not send yet stand in the
 * story as it is told now. Pure: nothing here reads or draws.
 */

import { isOnStory } from './kanban-remarks.js';
import { isRemarkable, picturesOf, tells } from './kanban-story.js';

/** @typedef {import('./kanban-remarks.js').OnPoint} OnPoint */
/** @typedef {import('./kanban-remarks.js').OnPicture} OnPicture */
/** @typedef {import('./kanban-story.js').Story} Story */
/** @typedef {import('./kanban-remarks.js').Remark<OnPoint | OnPicture>} OnTold */

/**
 * The place of a text of a part, or `null` for one that is not the agent's own word.
 * @param {import('./kanban-story.js').Part['part']} part
 * @param {string} quote the text
 * @param {number | null} nth its number in the part, where that has several
 * @returns {OnPoint | null}
 */
export const pointOf = (part, quote, nth) => (isRemarkable(part) ? { kind: 'point', part, nth, quote, commit: null } : null);

/** The place of a picture. @param {import('./kanban-story.js').Side<import('./kanban-story.js').Picture>} shot @returns {OnPicture} */
export const pictureOf = ({ view, side, caption, shows: { commit } }) => ({ kind: 'picture', view, side, caption, commit });

/** What tells a place of a story from its others, whatever the version of the story. @param {OnPoint | OnPicture} place */
const spotOf = (place) => (place.kind === 'point' ? `point ${place.part} ${place.quote}` : `picture ${place.view} ${place.side}`);

/** The spots a story has now. @param {Story} story */
const spotsIn = (story) => new Set([
  ...tells(story).flatMap((part) => (part.kind === 'views' ? [] : part.holds.map((text) => pointOf(part.part, text, null)))),
  ...picturesOf(story.views).map(pictureOf),
].flatMap((place) => (place === null ? [] : [spotOf(place)])));

/**
 * The remarks on a story by the places they are about, and those whose place the story does not have any
 * more. A picture that was made anew keeps the remarks on the one before it.
 * @param {readonly import('./kanban-remarks.js').Remark[]} remarks all that is not sent of a run
 * @param {Story} story as it is told now
 * @returns {{ on: (place: OnPoint | OnPicture) => readonly OnTold[], apart: readonly OnTold[] }}
 */
export function inStory(remarks, story) {
  const spots = spotsIn(story);
  const told = remarks.filter(isOnStory);
  return {
    on: (place) => told.filter((remark) => spotOf(remark) === spotOf(place)),
    apart: told.filter((remark) => !spots.has(spotOf(remark))),
  };
}
