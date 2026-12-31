// @ts-check
/**
 * What the change of a run is about, in the window of its item: the newest story in a part of its own,
 * where the one who runs it can remark on what it says and shows, and that of an earlier run folded in the
 * row of the run. The texts are an agent's and stay plain: no markup and no link is made of them.
 */

import { Anchor, Block, StateLabel } from './kanban-parts.js';
import { pullStateText } from './kanban-pulls.js';
import { PART_NAMES, newestTold, pullState, tells } from './kanban-story.js';
import { pointOf } from './kanban-story-remarks.js';
import { StoryRemarks, remarkingOn, useRemarksOn } from './kanban-story-remarks-view.js';
import { Views } from './kanban-views.js';
import { claimOfRun } from './kanban-whose.js';
import { h } from './preact.js';
import { tr, trOf } from './translate.js';

/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-parts.js').Open} Open */
/** @typedef {import('./kanban-story-remarks-view.js').Remarking} Remarking */
/** @typedef {{ story: import('./kanban-story.js').Story, pullRequests: Item['pullRequests'], open: Open }} StoryProps */

/** @typedef {import('./kanban-story.js').Holds} Holds */
/** @typedef {import('./kanban-parts.js').Children} Children */

/** @typedef {import('./kanban-story.js').Part['part']} PartName */

/**
 * A text of the story, with what is remarked on it.
 * @param {{ text: string, place: import('./kanban-remarks.js').OnPoint | null, remarking: Remarking | null }} props
 */
function Text({ text, place, remarking }) {
  const { button, remarks } = useRemarksOn(place, remarking);
  return [text, button, remarks];
}

/**
 * How each kind of a part is shown.
 * @type {{ [K in keyof Holds]: (holds: Holds[K], part: PartName, remarking: Remarking | null) => Children }}
 */
const SHOWN = {
  lead: (texts, part, remarking) => texts.map((text, at) => h(Text, { key: at, text, place: pointOf(part, text, null), remarking })),
  line: (texts, part, remarking) => texts.map((text, at) => h(Text, { key: at, text, place: pointOf(part, text, null), remarking })),
  list: (texts, part, remarking) => h('ul', {}, texts.map((text, at) => h('li', { key: at }, h(Text, { text, place: pointOf(part, text, at + 1), remarking })))),
  views: (views, _part, remarking) => h(Views, { views, remarking }),
};

/** @template {keyof Holds} K @param {{ part: import('./kanban-story.js').Part<K>, remarking: Remarking | null }} props */
const Part = ({ part: { part, kind, holds }, remarking }) => h(
  'div',
  {},
  h('dt', {}, PART_NAMES[part]),
  h('dd', { class: `change__${kind}` }, SHOWN[kind](holds, part, remarking)),
);

/** @param {StoryProps & { remarking?: Remarking | null, children?: Children }} props `children` stand under it */
function Story({ story, pullRequests, open, remarking = null, children }) {
  const state = pullState(story, pullRequests);
  return h(
    'div',
    { class: 'change' },
    story.title === '' ? null : h('p', { class: 'change__title' }, story.title),
    h(
      'dl',
      {},
      tells(story).map((part) => h(Part, { key: part.part, part, remarking })),
      h(
        'div',
        {},
        h('dt', {}, tr('Pull request')),
        h(
          'dd',
          { class: 'run__line' },
          h(Anchor, { link: story.pull.main, open, class: 'mini', title: story.pull.title, children: story.pull.label }),
          state === null ? null : h(StateLabel, { label: { words: pullStateText(state), drawn: 'tag', tone: state === 'open' ? 'review' : 'plain' } }),
        ),
      ),
    ),
    story.shared ? null : h('p', { class: 'faint row__more' }, tr('Only you see this.')),
    children,
  );
}

/**
 * The newest story of the item, when its reader is told one.
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   state: import('./kanban-state.js').KanbanState,
 *   item: Item,
 *   card: import('./kanban-cards.js').Card | null,
 *   writable: boolean,
 * }} props
 */
export function ItemStory({ kanban, state, item, card, writable }) {
  const run = newestTold(item.runs);
  if (run === null) {
    return null;
  }
  const claim = claimOfRun(card, run.run);
  const remarking = run.mine ? remarkingOn({ box: kanban.remarks, run, claim, writable }) : null;
  return h(Block, {
    title: trOf('a section', 'Change'),
    children: h(Story, {
      story: run.story,
      pullRequests: item.pullRequests,
      open: kanban.open,
      remarking,
      children: remarking === null ? null : h(StoryRemarks, { kanban, state, item, run, claim, writable, remarking }),
    }),
  });
}

/** The story of an earlier run, folded. @param {StoryProps} props */
export const FoldedStory = (props) => h(
  'details',
  { class: 'more-facts' },
  h('summary', {}, tr('What it changed')),
  h(Story, props),
);
