// @ts-check
/**
 * Remarking on the story of a run: the button beside each point and picture, what is remarked on it, and,
 * under the story, the remarks whose place it does not have any more and the way to send them all.
 */

import { Icon } from './kanban-parts.js';
import { RemarkBar } from './kanban-remark-bar.js';
import { RemarkView, shownOf } from './kanban-remark-view.js';
import { isSamePlace, placeCalled, placeKey } from './kanban-remarks.js';
import { inStory } from './kanban-story-remarks.js';
import { isTooLate, roomToSay } from './kanban-words.js';
import { h, useRef } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-remarks.js').OnPoint | import('./kanban-remarks.js').OnPicture} OnTold */
/** @typedef {import('./kanban-item.js').Run & { story: import('./kanban-story.js').Story }} Told */

/**
 * The remarks on a story, and the way to write one.
 * @typedef {object} Remarking
 * @property {import('./kanban-remark-view.js').Writing} writing
 * @property {ReturnType<typeof inStory>} placed
 * @property {(place: OnTold) => void} write opens the form of the remark on a place
 */

/**
 * @param {object} given
 * @param {import('./kanban-remark-view.js').Writing['box']} given.box
 * @param {Told} given.run
 * @param {import('./kanban-whose.js').RunClaim} given.claim
 * @param {boolean} given.writable
 * @returns {Remarking}
 */
export function remarkingOn({ box, run, claim, writable }) {
  const writing = {
    may: writable && !isTooLate(roomToSay(run, claim)),
    remarks: box.of(run.run),
    open: box.open(run.run),
    box,
    run: run.run,
    machine: run.machine?.id ?? null,
  };
  const placed = inStory(shownOf(writing), run.story);
  return {
    writing,
    placed,
    write: (place) => box.write(run.run, placed.on(place).find((one) => isSamePlace(one, place)) ?? { ...place, text: '' }),
  };
}

/**
 * The button that begins a remark on a place, and the remarks on it.
 * @param {OnTold | null} place `null` where nothing is to be remarked on
 * @param {Remarking | null} remarking `null` for one who does not run the work
 * @returns {{ button: Children, remarks: Children }}
 */
export function useRemarksOn(place, remarking) {
  const button = useRef(/** @type {HTMLButtonElement | null} */ (null));
  if (place === null || remarking === null) {
    return { button: null, remarks: null };
  }
  const { writing, placed, write } = remarking;
  const press = () => {
    const field = button.current?.closest('.change')?.querySelector('form.remark textarea');
    if (writing.open !== null && isSamePlace(writing.open, place) && field instanceof HTMLTextAreaElement) {
      field.focus();
    } else {
      write(place);
    }
  };
  return {
    button: writing.may
      ? h('button', {
        ref: button,
        type: 'button',
        class: 'remark-on',
        title: tr('Remark on this to the agent'),
        'aria-label': `${tr('Remark on {place}', { place: placeCalled(place) })}${place.kind === 'point' ? `: ${place.quote}` : ''}`,
        onClick: press,
      }, h(Icon, { name: 'remark' }))
      : null,
    remarks: placed.on(place).map((remark) => h(RemarkView, {
      key: placeKey(remark),
      remark,
      writing,
      back: () => button.current?.focus(),
      where: place.kind === 'picture' && remark.commit !== place.commit ? tr('Written on an earlier picture') : '',
    })),
  };
}

/** What stands in place of the bar while it is not known what waits for the agent. */
const NOT_READ = Object.freeze({
  reading: () => tr('Reading what waits for the agent…'),
  shown: () => tr('Reading what waits for the agent…'),
  missing: () => tr('The server has no such run of yours.'),
  failed: (/** @type {() => void} */ again) => [tr('What waits for the agent could not be read.'), ' ', h('button', { type: 'button', class: 'mini', onClick: again }, tr('Read it again'))],
});

/**
 * What stands under a story that is remarked on.
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   state: import('./kanban-state.js').KanbanState,
 *   item: import('./kanban-item.js').Item,
 *   run: Told,
 *   claim: import('./kanban-whose.js').RunClaim,
 *   writable: boolean,
 *   remarking: Remarking,
 * }} props
 */
export function StoryRemarks({ kanban, state: { feed, changes }, item, run, claim, writable, remarking: { writing, placed } }) {
  const { remarks } = writing;
  const paths = changes.value?.files.map(({ path }) => path) ?? [];
  // The message names the commit, so it waits for what the run changed, where the run told that.
  const isRead = feed !== null && feed.isRead && (feed.changed === null || changes.value !== null || changes.status !== 'reading');
  return [
    placed.apart.map((remark) => h(RemarkView, { key: placeKey(remark), remark, writing, where: tr('{place}, written on an earlier version', { place: placeCalled(remark) }) })),
    feed === null ? null : isRead
      ? h(RemarkBar, { key: 'bar', kanban, item, run, words: feed.words, paths, claim, writable })
      : remarks.length === 0 ? null : h('div', { key: 'wait', class: 'remark-bar', role: 'group', 'aria-label': tr('Remarks') }, h('p', { role: 'status' }, NOT_READ[feed.status](kanban.readNewSteps))),
  ];
}
