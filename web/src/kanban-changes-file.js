// @ts-check
/**
 * A changed file: its name and how much of it changed, its lines in one column or side by side, and the
 * remarks on them. The number of a line is the button that opens a remark on it. Tab goes from file to
 * file, and the arrows from line to line within one.
 */

import { besidesSpaces, hunksOf, pairsOf } from './kanban-diff.js';
import { Amount, Icon } from './kanban-parts.js';
import { RemarkView, shownOf } from './kanban-remark-view.js';
import { isSameLine, placed, sideOf } from './kanban-remarks.js';
import { h, useLayoutEffect, useMemo, useRef } from './preact.js';

/** @typedef {import('./kanban-changes.js').ChangedFile} ChangedFile */
/** @typedef {import('./kanban-diff.js').Line} Line */
/** @typedef {import('./kanban-remarks.js').Remark} Remark */

/** How the lines are laid out. @typedef {{ split: boolean, wrap: boolean, spaces: boolean }} Reading */

/** @typedef {import('./kanban-remark-view.js').Writing} Writing */

const MARKS = Object.freeze({ added: '+', removed: '−', kept: ' ' });
const SAID = Object.freeze({ added: 'added ', removed: 'removed ', kept: '' });

/** Why a file has no lines to show. */
const NO_LINES = Object.freeze({
  binary: 'Git shows no lines of this file: it holds no text, or the repository says not to show them.',
  left_out: 'Its lines are not here: they are too many, or the connection of the run’s machine was too slow for them. Read them in the repository.',
});

/** The number of a line on the side it is remarked on. @param {Line} line */
const numberOf = (line) => (sideOf(line) === 'old' ? line.old : line.now) ?? 0;

/** @param {Line} line */
const placeOf = (line) => `${sideOf(line)} ${numberOf(line)}`;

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

/** @param {Remark} remark */
const keyOf = ({ side, line, commit }) => `${side} ${line} ${commit}`;

/**
 * The lines of a file, each with the remarks on it.
 * @param {{ file: ChangedFile, reading: Reading, writing: Writing }} props
 */
function Lines({ file: { path, patch }, reading: { split, wrap, spaces }, writing }) {
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  const hunks = useMemo(
    () => (patch.kind === 'text' ? hunksOf(patch.text) : []).map(({ name, lines }) => ({ name, lines: spaces ? besidesSpaces(lines) : lines })),
    [patch, spaces],
  );
  const all = hunks.flatMap(({ lines }) => lines);
  const first = all[0];
  const { on, apart } = placed(shownOf(writing, (remark) => remark.path === path), all);

  /** @param {Line} line */
  const back = (line) => () => {
    const button = box.current?.querySelector(`[data-line="${placeOf(line)}"]`);
    if (button instanceof HTMLButtonElement) {
      button.focus();
    }
  };
  /** @param {Line} line */
  const under = (line) => (on.get(line) ?? []).map((remark) => h(RemarkView, { key: keyOf(remark), remark, writing, back: back(line) }));
  /** @param {Line} line */
  const remarkOn = (line) => {
    const remark = on.get(line)?.[0] ?? {
      path, side: sideOf(line), line: numberOf(line), quote: line.text, text: '', commit: writing.commit,
    };
    if (writing.open !== null && isSameLine(writing.open, remark)) {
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
          'aria-label': `Remark on ${SAID[line.kind]}line ${number}: ${line.text.trim() || 'empty'}`,
          onClick: () => remarkOn(line),
        }, h('span', { 'aria-hidden': 'true' }, number))
        : h('span', { class: 'ln' }, number),
      h(
        'code',
        {},
        h('span', { class: 'sign', 'aria-hidden': 'true' }, MARKS[line.kind]),
        line.text === '' ? ' ' : line.text,
        line.cut ? h('span', { class: 'dl__cut' }, 'no line break at the end') : null,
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
    apart.map((remark) => h(RemarkView, { key: keyOf(remark), remark, writing, where: `Line ${remark.line}` })),
    patch.kind === 'text' ? null : h('p', { class: 'dfile__none' }, NO_LINES[patch.kind]),
    patch.kind === 'text' && all.length === 0 ? h('p', { class: 'dfile__none' }, 'None of its lines changed.') : null,
    all.length === 0 ? null : h(
      'div',
      {
        ref: box,
        class: `diff${wrap ? ' diff--wrap' : ''}${split ? ' diff--split' : ''}`,
        role: 'group',
        'aria-label': `Lines of ${path}`,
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
    return `moved from ${from}`;
  }
  return { added: 'new file', deleted: 'deleted', changed: '' }[kind];
};

/**
 * @param {{ id: string, file: ChangedFile, folded: boolean, fold: () => void, reading: Reading, writing: Writing }} props
 */
export function FileChange({ id, file, folded, fold, reading, writing }) {
  const { split, wrap, spaces } = reading;
  const { commit, may, remarks, open } = writing;
  const said = became(file);
  // Drawn again only for what the lines show: a file has thousands of them, and the page is drawn for each step.
  const lines = useMemo(() => (folded ? null : h(Lines, { file, reading, writing })), [file, folded, split, wrap, spaces, commit, may, remarks, open]);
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
    ),
    lines,
  );
}
