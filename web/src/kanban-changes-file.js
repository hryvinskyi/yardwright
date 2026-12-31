// @ts-check
/**
 * A changed file: its name and how much of it changed, its lines in one column or side by side, and the
 * remarks on them. The number of a line is the button that opens a remark on it. Tab goes from file to
 * file, and the arrows from line to line within one.
 */

import { besidesSpaces, firstChanged, hunksOf, pairsOf } from './kanban-diff.js';
import { placed, sideOf } from './kanban-line-places.js';
import { Amount, Hidden, Icon } from './kanban-parts.js';
import { RemarkView, shownOf } from './kanban-remark-view.js';
import { isOnLine, isSamePlace, placeKey } from './kanban-remarks.js';
import { toldOf } from './kanban-reviewers.js';
import { TalkView, talkKey } from './kanban-reviewers-view.js';
import { h, useLayoutEffect, useMemo, useRef } from './preact.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./kanban-changes.js').ChangedFile} ChangedFile */
/** @typedef {import('./kanban-diff.js').Line} Line */
/** @typedef {import('./kanban-reviewers.js').Talk} Talk */

/** How the lines are laid out. @typedef {{ split: boolean, wrap: boolean, spaces: boolean }} Reading */

/** What is remarked on the lines, with the commit they are of. @typedef {import('./kanban-remark-view.js').Writing & { commit: string }} LineWriting */

const MARKS = Object.freeze({ added: '+', removed: '−', kept: ' ' });
const CALLED = Object.freeze({
  added: (/** @type {number | null} */ line) => tr('added line {line}', { line: line ?? '' }),
  removed: (/** @type {number | null} */ line) => tr('removed line {line}', { line: line ?? '' }),
  kept: (/** @type {number | null} */ line) => tr('line {line}', { line: line ?? '' }),
});

/** Why a file has no lines to show. */
const NO_LINES = Object.freeze({
  binary: tr('Git shows no lines of this file: it holds no text, or the repository says not to show them.'),
  left_out: tr('Its lines are not here: they are too many, or the connection of the run’s machine was too slow for them. Read them in the repository.'),
});

/** The number of a line on the side it is remarked on. @param {Line} line */
const numberOf = (line) => (sideOf(line) === 'old' ? line.old : line.now) ?? 0;

/** @param {Line} line */
const placeOf = (line) => `${sideOf(line)} ${numberOf(line)}`;

/**
 * A conversation whose line is not in sight.
 * @param {{ talk: Talk, writing: LineWriting, now: Date, inFile?: boolean }} props `inFile` when its file is
 */
export function TalkApart({ talk, writing, now, inFile = false }) {
  const { path, side, line, quote } = talk;
  const place = line === null ? tr('the whole file') : tr('line {line}', { line });
  return h(TalkView, {
    talk,
    now,
    where: inFile ? place : `${path}, ${place}`,
    add: writing.may && line !== null
      ? () => writing.box.add(writing.run, { kind: 'line', path, side, line, quote, commit: writing.commit, asReviewed: true }, toldOf(talk))
      : null,
  });
}

/** Arrows go from line to line. @param {KeyboardEvent} event */
function byArrows(event) {
  const { key, target, currentTarget } = event;
  const step = { ArrowDown: 1, ArrowUp: -1 }[key] ?? 0;
  if (step === 0 || !(target instanceof HTMLButtonElement) || !(currentTarget instanceof HTMLElement) || !target.matches('.ln')) {
    return;
  }
  event.preventDefault();
  const lines = Array.from(currentTarget.querySelectorAll('button.ln'));
  const next = lines[lines.indexOf(target) + step];
  if (next instanceof HTMLButtonElement) {
    next.focus();
  }
}

/**
 * The lines of a file, each with what reviewers said on it and the remarks.
 * @param {{ file: ChangedFile, reading: Reading, writing: LineWriting, talks: readonly Talk[], now: Date }} props
 */
function Lines({ file: { path, patch }, reading: { split, wrap, spaces }, writing, talks, now }) {
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  const hunks = useMemo(
    () => (patch.kind === 'text' ? hunksOf(patch.text) : []).map(({ name, lines }) => ({ name, lines: spaces ? besidesSpaces(lines) : lines })),
    [patch, spaces],
  );
  const all = hunks.flatMap(({ lines }) => lines);
  const first = all[0];
  const { on, apart } = placed(shownOf(writing).filter(isOnLine).filter((remark) => remark.path === path), all);
  const said = placed(talks, all);

  /** @param {Line} line */
  const back = (line) => () => {
    const button = box.current?.querySelector(`[data-line="${placeOf(line)}"]`);
    if (button instanceof HTMLButtonElement) {
      button.focus();
    }
  };
  /** @param {Line} line @returns {import('./kanban-remarks.js').OnLine} */
  const at = (line) => ({ kind: 'line', path, side: sideOf(line), line: numberOf(line), quote: line.text, commit: writing.commit });
  /** Adds a conversation to the remark on its line. @param {Line} line @param {Talk} talk */
  const addTo = (line, talk) => {
    const { text, ...place } = on.get(line)?.[0] ?? { ...at(line), text: '' };
    writing.box.add(writing.run, place, toldOf(talk));
  };
  /** @param {Line} line */
  const under = (line) => [
    ...(said.on.get(line) ?? []).map((talk) => h(TalkView, { key: talkKey(talk), talk, now, add: writing.may ? () => addTo(line, talk) : null })),
    ...(on.get(line) ?? []).map((remark) => h(RemarkView, { key: placeKey(remark), remark, writing, back: back(line) })),
  ];
  /** @param {Line} line */
  const remarkOn = (line) => {
    const remark = on.get(line)?.[0] ?? { ...at(line), text: '' };
    if (writing.open !== null && isSamePlace(writing.open, remark)) {
      const field = box.current?.querySelector('form.remark textarea');
      if (field instanceof HTMLTextAreaElement) {
        field.focus();
      }
      return;
    }
    writing.box.write(writing.run, remark);
  };

  /** @param {Line} line @param {'old' | 'now'} [side] which of its numbers is shown */
  const row = (line, side = sideOf(line)) => {
    const number = side === 'old' ? line.old : line.now;
    // A line that stands on both sides is remarked on as it is now.
    const isButton = writing.may && side === sideOf(line);
    return h(
      'div',
      { class: `dl dl--${line.kind}` },
      isButton
        ? h('button', {
          type: 'button',
          class: 'ln',
          tabIndex: line === first ? 0 : -1,
          'data-line': placeOf(line),
          'aria-label': tr('Remark on {place}: {text}', { place: CALLED[line.kind](number), text: line.text.trim() || tr('empty') }),
          onClick: () => remarkOn(line),
        }, h('span', { 'aria-hidden': 'true' }, number))
        : h('span', { class: 'ln' }, number),
      h(
        'code',
        {},
        h('span', { class: 'sign', 'aria-hidden': 'true' }, MARKS[line.kind]),
        line.text === '' ? ' ' : line.text,
        line.cut ? h('span', { class: 'dl__cut' }, tr('no line break at the end')) : null,
      ),
    );
  };

  /** @param {readonly Line[]} lines */
  const inOne = (lines) => lines.map((line) => [row(line), under(line)]);
  /** @param {readonly Line[]} lines */
  const inTwo = (lines) => pairsOf(lines).map(({ before, after }) => [
    h(
      'div',
      { class: 'pairline' },
      before === null ? h('div', { class: 'dl dl--none' }) : row(before, 'old'),
      after === null ? h('div', { class: 'dl dl--none' }) : row(after, 'now'),
    ),
    before === null || before === after ? null : under(before),
    after === null ? null : under(after),
  ]);

  return [
    said.apart.map((talk) => h(TalkApart, { key: talkKey(talk), talk, writing, now, inFile: true })),
    apart.map((remark) => h(RemarkView, { key: placeKey(remark), remark, writing, where: tr('Line {line}', { line: remark.line }) })),
    patch.kind === 'text' ? null : h('p', { class: 'dfile__none' }, NO_LINES[patch.kind]),
    patch.kind === 'text' && all.length === 0 ? h('p', { class: 'dfile__none' }, tr('None of its lines changed.')) : null,
    all.length === 0 ? null : h(
      'div',
      {
        ref: box,
        class: `diff${wrap ? ' diff--wrap' : ''}${split ? ' diff--split' : ''}`,
        role: 'group',
        'aria-label': tr('Lines of {path}', { path }),
        onKeyDown: byArrows,
      },
      hunks.map(({ name, lines }, at) => [
        at === 0 && name === '' ? null : h('div', { class: 'hunk' }, name === '' ? '⋯' : name),
        (split ? inTwo : inOne)(lines),
      ]),
    ),
  ];
}

/** What became of a file, where its name does not say it. @param {ChangedFile} file */
const became = ({ kind, from }) => {
  if (from !== null) {
    return tr('moved from {from}', { from });
  }
  return { added: tr('new file'), deleted: tr('deleted'), changed: '' }[kind];
};

/** Where the files of a run are on its machine, and the editor that opens them there. @typedef {{ tree: string, editor: import('./editors.js').Editor }} Desk */

/** The way into the editor, at the first line that changed. @param {{ file: ChangedFile, desk: Desk }} props */
function ToEditor({ file: { path, patch }, desk: { tree, editor } }) {
  const line = useMemo(() => (patch.kind === 'text' ? firstChanged(hunksOf(patch.text)) : null), [patch]);
  return h('a', { class: 'mini dfile__editor', href: editor.linkTo(`${tree}/${path}`, line ?? 1) }, trWith('Open {path} in {editor}', { path: h(Hidden, { children: path }), editor: editor.name }));
}

/**
 * @param {{ id: string, file: ChangedFile, folded: boolean, fold: () => void, reading: Reading, writing: LineWriting, talks: readonly Talk[], desk: Desk | null, now: Date }} props
 *   `talks` is what reviewers said on the file
 */
export function FileChange({ id, file, folded, fold, reading, writing, talks, desk, now }) {
  const { split, wrap, spaces } = reading;
  const { commit, may, remarks, open } = writing;
  const said = became(file);
  // Drawn again only for what the lines show: a file has thousands of them, and the page is drawn for each step.
  const lines = useMemo(() => (folded ? null : h(Lines, { file, reading, writing, talks, now })), [file, folded, split, wrap, spaces, commit, may, remarks, open, talks]);
  return h(
    'section',
    { class: 'dfile', id, 'aria-label': file.path },
    h(
      'header',
      { class: 'dfile__head' },
      h(
        'button',
        { type: 'button', class: 'dfile__fold', 'aria-expanded': String(!folded), onClick: fold },
        h(Icon, { name: 'chevron' }),
        h('span', { class: 'mono' }, file.path),
      ),
      said === '' ? null : h('span', { class: 'tag' }, said),
      h(Amount, file),
      desk === null || file.kind === 'deleted' ? null : h(ToEditor, { file, desk }),
    ),
    lines,
  );
}
