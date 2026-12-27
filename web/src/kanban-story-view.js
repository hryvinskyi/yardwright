// @ts-check
/**
 * What the change of a run is about, in the window of its item: the newest story in a part of its own,
 * and that of an earlier run folded in the row of the run. The texts are an agent's and stay plain: no
 * markup and no link is made of them.
 */

import { Anchor, Block, StateLabel } from './kanban-parts.js';
import { newestStory, pullState, tells } from './kanban-story.js';
import { Views } from './kanban-views.js';
import { h } from './preact.js';

/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-parts.js').Open} Open */
/** @typedef {{ story: import('./kanban-story.js').Story, pullRequests: Item['pullRequests'], open: Open }} StoryProps */

/** @typedef {import('./kanban-story.js').Holds} Holds */
/** @typedef {import('./kanban-parts.js').Children} Children */

/** How each kind of a part is shown. @type {{ [K in keyof Holds]: (holds: Holds[K]) => Children }} */
const SHOWN = {
  lead: (texts) => [...texts],
  line: (texts) => [...texts],
  list: (texts) => h('ul', {}, texts.map((one, at) => h('li', { key: at }, one))),
  views: (views) => h(Views, { views }),
};

/** @template {keyof Holds} K @param {{ part: import('./kanban-story.js').Part<K> }} props */
const Part = ({ part: { name, kind, holds } }) => h(
  'div',
  {},
  h('dt', {}, name),
  h('dd', { class: `change__${kind}` }, SHOWN[kind](holds)),
);

/** @param {StoryProps} props */
function Story({ story, pullRequests, open }) {
  const state = pullState(story, pullRequests);
  return h(
    'div',
    { class: 'change' },
    story.title === '' ? null : h('p', { class: 'change__title' }, story.title),
    h(
      'dl',
      {},
      tells(story).map((part) => h(Part, { key: part.name, part })),
      h(
        'div',
        {},
        h('dt', {}, 'Pull request'),
        h(
          'dd',
          { class: 'run__line' },
          h(Anchor, { link: story.pull.main, open, class: 'mini', title: story.pull.title, children: story.pull.label }),
          state === null ? null : h(StateLabel, { label: { words: state, drawn: 'tag', tone: state === 'open' ? 'review' : 'plain' } }),
        ),
      ),
    ),
    story.shared ? null : h('p', { class: 'faint row__more' }, 'Only you see this.'),
  );
}

/** The newest story of the item, when its reader is told one. @param {{ item: Item, open: Open }} props */
export function ItemStory({ item: { runs, pullRequests }, open }) {
  const story = newestStory(runs);
  return story === null ? null : h(Block, { title: 'Change', children: h(Story, { story, pullRequests, open }) });
}

/** The story of an earlier run, folded. @param {StoryProps} props */
export const FoldedStory = (props) => h(
  'details',
  { class: 'more-facts' },
  h('summary', {}, 'What it changed'),
  h(Story, props),
);
