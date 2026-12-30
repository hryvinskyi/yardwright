// @ts-check
/**
 * What the programs of a run printed, in the window of its item: the list of the outputs by the rounds of
 * the work, and all of the one that is chosen, from its end on. It grows while its program works, and
 * what a person reads stays where it is.
 */

import { lengthText, sizeText } from './amount-text.js';
import { Unanswered, named } from './kanban-machine-view.js';
import { Finding, Marked, useSearch } from './kanban-output-find.js';
import { Anchor, When } from './kanban-parts.js';
import { pathOf } from './kanban-paths.js';
import { beginsAt, byRound, endsAt, isBad, piecesOf, textOf } from './kanban-printed.js';
import { useReadingPlace } from './kanban-reading-place.js';
import { h, useLayoutEffect, useMemo, useRef } from './preact.js';

/** @typedef {import('./kanban-machine-answer.js').Output} Output */
/** @typedef {import('./kanban-output-feed.js').OutputsState} OutputsState */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/** What the run was at when it started a program, in words. @type {Readonly<Record<Output['stage'], string>>} */
const STAGES = Object.freeze({
  preparing: 'preparing',
  opening: 'opening its tree',
  implementing: 'implementing',
  checking: 'checking',
  reviewing: 'reviewing',
  publishing: 'publishing',
});

/** How a program ended, in words. @type {Readonly<Record<NonNullable<Output['end']>, string>>} */
const ENDS = Object.freeze({
  passed: 'passed',
  failed: 'failed',
  expected_failure: 'failed',
  unexpected_pass: 'passed',
  disturbed: 'failed for another reason than the work',
  stopped: 'was stopped',
  out_of_time: 'ran out of time',
  unknown: 'nobody saw it end',
});

/** What there is to add of a command that had to fail. @type {Readonly<Partial<Record<NonNullable<Output['end']>, string>>>} */
const HAD_TO_FAIL = Object.freeze({ expected_failure: ', as it had to', unexpected_pass: ', though it had to fail' });

/** The same where there is little room. @type {Readonly<Record<NonNullable<Output['end']>, string>>} */
const ENDS_IN_SHORT = Object.freeze({
  passed: 'passed',
  failed: 'failed',
  expected_failure: 'failed as it had to',
  unexpected_pass: 'passed, had to fail',
  disturbed: 'disturbed',
  stopped: 'stopped',
  out_of_time: 'out of time',
  unknown: 'end not seen',
});

/** @param {Output} output */
const nameOf = ({ program, stream }) => (stream === 'err' ? `${program} (errors)` : program);

/** How an output stands, as a mark with its word. @param {{ output: Output }} props */
const Stands = ({ output }) => h(
  'span',
  { class: `state${isBad(output) ? ' is-bad' : ''}` },
  output.end === null ? h('i', { class: 's s--working' }) : null,
  output.end === null ? 'works' : ENDS_IN_SHORT[output.end],
);

/**
 * The outputs, by the rounds of the work, with the chosen one in sight.
 * @param {{ kanban: Kanban, item: number, run: string, outputs: readonly Output[], chosen: number | null }} props
 */
function Outputs({ kanban, item, run, outputs, chosen }) {
  const list = useRef(/** @type {HTMLElement | null} */ (null));
  useLayoutEffect(() => list.current?.querySelector('[aria-current]')?.scrollIntoView({ block: 'nearest' }), [chosen]);
  return h(
    'nav',
    { ref: list, class: 'tree', 'aria-label': 'Outputs' },
    [...byRound(outputs)].map(([round, inside]) => h(
      'div',
      { key: round },
      h('p', { class: 'tree__dir' }, `Round ${round}`),
      h('ul', {}, inside.map((output) => h('li', { key: output.number }, h(
        Anchor,
        {
          link: { href: pathOf({ item, part: { run, helper: null, shows: 'output', output: output.number } }), outside: false },
          open: kanban.open,
          class: 'printed',
          ...(output.number === chosen ? { 'aria-current': /** @type {const} */ ('true') } : {}),
          children: [
            h('span', { class: 'tree__name' }, nameOf(output)),
            h(Stands, { output }),
            h('small', {}, `${STAGES[output.stage]} · ${sizeText(output.size)}${output.isKept ? '' : ', deleted'}`),
          ],
        },
      )))),
    )),
  );
}

/** What program it is, and how it went. @param {{ output: Output, now: Date }} props */
function About({ output, now }) {
  const { stage, round, began, ended, end } = output;
  const took = ended === null ? null : lengthText(ended.getTime() - began.getTime());
  return h(
    'p',
    { role: 'status' },
    h('b', {}, nameOf(output)),
    ` · ${STAGES[stage]}, round ${round} · `,
    h('span', { class: `state${isBad(output) ? ' is-bad' : ''}` }, end === null ? 'works now' : `${ENDS[end]}${took === null ? '' : ` after ${took}`}${HAD_TO_FAIL[end] ?? ''}`),
    ' · began ',
    h(When, { at: began, now }),
  );
}

/** What is said in place of a text that is not there. @param {{ output: Output, state: OutputsState }} props */
function NoText({ output, state: { held, status, isGone } }) {
  if (isGone) {
    return h('p', { class: 'dim', role: 'status' }, 'What it printed is not on its machine any more.');
  }
  if (held === null) {
    return status === 'reading' || status === 'shown' ? h('p', { class: 'dim', role: 'status' }, 'Reading what it printed…') : null;
  }
  return h('p', { class: 'dim', role: 'status' }, output.end === null ? 'It printed nothing yet.' : 'It printed nothing.');
}

/**
 * An output, from its end on.
 * @param {{
 *   kanban: Kanban,
 *   output: Output,
 *   state: OutputsState,
 *   problem: import('./kanban-parts.js').Children,
 *   wrap: boolean,
 *   turnWrap: () => void,
 *   copy: (text: string, said: string) => void,
 *   now: Date,
 * }} props `problem` says why nothing new comes
 */
function Printed({ kanban, output, state, problem, wrap, turnWrap, copy, now }) {
  const { held, readingOlder } = state;
  const pieces = useMemo(() => (held === null ? [] : piecesOf(held)), [held]);
  const { box, below, onScroll, toEnd, stay } = useReadingPlace(held === null ? 0 : endsAt(held), { onLeave: kanban.readsAbove });
  const search = useSearch(pieces, box, stay);
  const before = held === null ? 0 : beginsAt(held);

  return [
    h(
      'div',
      { class: 'changes__bar' },
      h(About, { output, now }),
      h(
        'div',
        { class: 'changes__opts' },
        pieces.length === 0 ? null : h(Finding, { search }),
        h('label', { class: 'check' }, h('input', { type: 'checkbox', checked: wrap, onChange: turnWrap }), 'Wrap lines'),
        pieces.length === 0 ? null : h(
          'button',
          { type: 'button', class: 'mini', onClick: () => copy(textOf(pieces), before === 0 ? 'Output copied.' : 'What is read of the output is copied.') },
          'Copy',
        ),
      ),
      problem === null ? null : h('div', { class: 'printed__problem' }, problem),
    ),
    h(
      'div',
      { ref: box, class: `printed__text${wrap ? ' is-wrapped' : ''}`, tabIndex: 0, role: 'region', 'aria-label': `What ${nameOf(output)} printed`, onScroll },
      h(
        'div',
        {},
        before === 0 ? null : h(
          'p',
          { class: 'printed__before' },
          readingOlder ? h('span', { role: 'status' }, 'Reading what was printed before…') : [
            `${sizeText(before)} ${search.words === '' ? 'more was printed before this. ' : 'before this was not looked through. '}`,
            h('button', { type: 'button', class: 'mini', onClick: kanban.readOlderOutput }, 'Earlier output'),
          ],
        ),
        pieces.length === 0 ? h(NoText, { output, state }) : pieces.map((piece) => h(
          'div',
          { key: piece.from, 'data-seq': String(piece.from) },
          h(Marked, { piece, search }),
        )),
      ),
    ),
    h('div', { class: 'session__foot printed__foot' }, below ? h('button', { type: 'button', class: 'btn session__newest', onClick: toEnd }, 'New output below') : null),
  ];
}

/** What stands in place of the outputs. @param {{ title: string, children: import('./kanban-parts.js').Children }} props */
const Instead = ({ title, children }) => h('div', { class: 'notice-page' }, h('h2', {}, title), children);

/**
 * What the programs of a run printed, or why it is not told.
 * @param {{
 *   kanban: Kanban,
 *   item: number,
 *   run: import('./kanban-item.js').Run,
 *   isAtWork: boolean,
 *   state: OutputsState,
 *   wrap: boolean,
 *   turnWrap: () => void,
 *   copy: (text: string, said: string) => void,
 *   now: Date,
 * }} props
 */
export function OutputView({ kanban, item, run, isAtWork, state, wrap, turnWrap, copy, now }) {
  const { status, says, outputs, chosen, isGone } = state;
  const host = run.machine?.host ?? null;
  const output = outputs?.find(({ number }) => number === chosen) ?? null;
  const command = `yw run log ${run.run}${output === null ? '' : ` --output ${output.number}`}`;
  const problem = status === 'reading' || status === 'shown' ? null : h(Unanswered, { why: status, host, command, says });
  if (outputs === null) {
    return problem === null
      ? h('p', { class: 'dim changes__wait', role: 'status' }, `Asking ${named(host)} what the programs printed…`)
      : h(Instead, { title: 'What the programs printed is not told now', children: problem });
  }
  if (outputs.length === 0) {
    return h(Instead, {
      title: isAtWork ? 'Nothing was printed yet' : 'Nothing is kept of what its programs printed',
      children: problem ?? h('p', {}, isAtWork
        ? 'The output of each program is here from the moment the run starts it.'
        : 'It started none, or its yw was older and kept no list of them.'),
    });
  }
  return h(
    'div',
    { class: 'changes changes--output' },
    h(Outputs, { kanban, item, run: run.run, outputs, chosen }),
    output === null
      ? h('div', { class: 'changes__bar' }, h('p', { role: 'status' }, isGone ? 'The run has no such output. Choose one of these.' : 'Choose an output.'), problem)
      : h(Printed, { key: output.number, kanban, output, state, problem, wrap, turnWrap, copy, now }),
  );
}
