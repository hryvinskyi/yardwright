// @ts-check
/**
 * How a change looks, in the story of its run: each view under its caption, before the change and after
 * it side by side, and each picture shown large when it is pressed. Its owner can remark on a picture, also
 * while it is large.
 */

import { picturesOf, sidesOf } from './kanban-story.js';
import { pictureOf } from './kanban-story-remarks.js';
import { useRemarksOn } from './kanban-story-remarks-view.js';
import { LargePicture, Viewer } from './kanban-viewer.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-story.js').Picture} Picture */
/** @typedef {import('./kanban-story.js').Side<Picture>} Shot */
/** @typedef {import('./kanban-story-remarks-view.js').Remarking} Remarking */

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
    ? h('span', { id: wordsId }, tr('The picture could not be shown.'))
    : h('img', { loading: 'lazy', width, height, src: address, alt: '', draggable: false, onError: () => setBroken(true) }));
}

/** @param {{ side: import('./kanban-story.js').Side, isNew: boolean, open: (key: string) => void, remarking: Remarking | null }} props */
function SideView({ side, isNew, open, remarking }) {
  const { shows } = side;
  const { button, remarks } = useRemarksOn('instead' in shows ? null : pictureOf({ ...side, shows }), remarking);
  return h(
    'div',
    { class: 'change__side' },
    h(
      'p',
      {},
      h('b', {}, side.title),
      'commit' in shows ? [' ', h(Commit, { commit: shows.commit })] : null,
      isNew ? h('span', { class: 'faint' }, ` ${tr('New, or not shown before')}`) : null,
      button,
    ),
    'instead' in shows
      ? h('p', { class: 'change__frame change__frame--words' }, shows.instead)
      : h(Frame, { key: shows.address, shot: { ...side, shows }, open }),
    remarks,
  );
}

/**
 * @param {Shot} shot
 * @param {((shot: Shot) => void) | null} remark begins a remark on the picture
 * @returns {import('./kanban-viewer.js').Shown}
 */
const large = (shot, remark) => {
  const { address, width, height, commit } = shot.shows;
  return {
    key: shot.key,
    opener: frameId(shot),
    name: shot.name,
    about: [`${width} × ${height} · `, h(Commit, { commit })],
    href: address,
    saveAs: `${shot.key}.png`,
    actions: remark === null ? null : h('button', { type: 'button', class: 'btn', onClick: () => remark(shot) }, tr('Remark…')),
    // What has the focus stays there while the picture in it changes, so the keys go on working.
    content: h(
      'div',
      { class: 'viewer__page', tabIndex: 0, role: 'group', 'aria-label': shot.name },
      h(LargePicture, { key: address, href: address, name: shot.name, sides: { width, height } }),
    ),
  };
};

/** @param {{ views: readonly import('./kanban-story.js').View[], remarking: Remarking | null }} props */
export function Views({ views, remarking }) {
  const [first, setFirst] = useState(/** @type {import('./kanban-viewer.js').Shown | null} */ (null));
  const wanted = useRef(/** @type {Shot | null} */ (null));
  const write = remarking === null || !remarking.writing.may ? null : remarking.write;
  const all = picturesOf(views).map((shot) => large(shot, write === null ? null : () => {
    wanted.current = shot;
    setFirst(null);
  }));
  // What closes gives the focus back to its picture, and nothing under it takes the focus before that.
  useLayoutEffect(() => {
    const shot = wanted.current;
    if (first === null && shot !== null) {
      wanted.current = null;
      write?.(pictureOf(shot));
    }
  }, [first]);
  /** @param {string} key */
  const open = (key) => setFirst(all.find((one) => one.key === key) ?? null);
  return [
    views.map((view) => h(
      'figure',
      { key: view.name },
      h('figcaption', {}, view.caption),
      h('div', { class: 'change__pair' }, sidesOf(view).map((side) => h(SideView, { key: side.key, side, isNew: view.before === null, open, remarking }))),
    )),
    first === null
      ? null
      : h(Viewer, { all, first, ways: { before: tr('Previous picture'), after: tr('Next picture') }, goneWords: tr('The story does not show this picture any more.'), close: () => setFirst(null) }),
  ];
}
