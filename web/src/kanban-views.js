// @ts-check
/**
 * How a change looks, in the story of its run: each view under its caption, before the change and after
 * it side by side, and each picture shown large when it is pressed.
 */

import { picturesOf, sidesOf } from './kanban-story.js';
import { LargePicture, Viewer } from './kanban-viewer.js';
import { h, useState } from './preact.js';

/** @typedef {import('./kanban-story.js').Picture} Picture */
/** @typedef {import('./kanban-story.js').Side<Picture>} Shot */

/** How much of the name of a commit is shown. */
const SHORT = 7;

/**
 * The element a picture opens from. A page may tell the stories of several runs with a view of the same
 * name, and the address of a picture names its run.
 * @param {Shot} shot
 */
const frameId = ({ key, shows }) => `kb-shot-${key}-${shows.address}`;

/** @param {{ commit: string }} props */
const Commit = ({ commit }) => h('span', { class: 'mono faint', title: commit }, commit.slice(0, SHORT));

/**
 * A picture from its top edge, as wide as its frame; it is read when it comes near the screen.
 * @param {{ shot: Shot, open: (key: string) => void }} props
 */
function Frame({ shot, open }) {
  const [broken, setBroken] = useState(false);
  const { address, width, height } = shot.shows;
  const id = frameId(shot);
  const wordsId = `${id}-words`;
  return h('button', {
    type: 'button',
    class: `change__frame${broken ? ' change__frame--words' : ''}`,
    id,
    'aria-label': shot.name,
    'aria-describedby': broken ? wordsId : undefined,
    onClick: () => open(shot.key),
  }, broken
    ? h('span', { id: wordsId }, 'The picture could not be shown.')
    : h('img', { loading: 'lazy', width, height, src: address, alt: '', draggable: false, onError: () => setBroken(true) }));
}

/** @param {{ side: import('./kanban-story.js').Side, isNew: boolean, open: (key: string) => void }} props */
function SideView({ side, isNew, open }) {
  const { shows } = side;
  return h(
    'div',
    { class: 'change__side' },
    h(
      'p',
      {},
      h('b', {}, side.title),
      'commit' in shows ? [' ', h(Commit, { commit: shows.commit })] : null,
      isNew ? h('span', { class: 'faint' }, ' New, or not shown before') : null,
    ),
    'instead' in shows
      ? h('p', { class: 'change__frame change__frame--words' }, shows.instead)
      : h(Frame, { key: shows.address, shot: { ...side, shows }, open }),
  );
}

/** @param {Shot} shot @returns {import('./kanban-viewer.js').Shown} */
const large = (shot) => {
  const { address, width, height, commit } = shot.shows;
  return {
    key: shot.key,
    opener: frameId(shot),
    name: shot.name,
    about: [`${width} × ${height} · `, h(Commit, { commit })],
    href: address,
    saveAs: `${shot.key}.png`,
    // What has the focus stays there while the picture in it changes, so the keys go on working.
    content: h(
      'div',
      { class: 'viewer__page', tabIndex: 0, role: 'group', 'aria-label': shot.name },
      h(LargePicture, { key: address, href: address, name: shot.name, sides: { width, height } }),
    ),
  };
};

/** @param {{ views: readonly import('./kanban-story.js').View[] }} props */
export function Views({ views }) {
  const [first, setFirst] = useState(/** @type {import('./kanban-viewer.js').Shown | null} */ (null));
  const all = picturesOf(views).map(large);
  /** @param {string} key */
  const open = (key) => setFirst(all.find((one) => one.key === key) ?? null);
  return [
    views.map((view) => h(
      'figure',
      { key: view.name },
      h('figcaption', {}, view.caption),
      h('div', { class: 'change__pair' }, sidesOf(view).map((side) => h(SideView, { key: side.key, side, isNew: view.before === null, open }))),
    )),
    first === null
      ? null
      : h(Viewer, { all, first, kind: 'picture', goneWords: 'The story does not show this picture any more.', close: () => setFirst(null) }),
  ];
}
