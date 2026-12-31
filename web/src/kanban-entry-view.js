// @ts-check
/**
 * The entries of a session drawn: what the agent said, ran and changed, its helpers, the checks and
 * the questions. What can be long is folded, and says while folded how it ended. What an agent or a
 * person wrote has its marks drawn; what a tool was given or printed is shown as it is.
 */

import { lengthText } from './amount-text.js';
import { formatted } from './formatted.js';
import { isUnderWay, linesChanged } from './kanban-entries.js';
import { At, Box, FileName } from './kanban-entry-parts.js';
import { cutText, refusalWords } from './kanban-entry-words.js';
import { Anchor, Hidden, Icon, Linked, blocksOf } from './kanban-parts.js';
import { NotReviewed, ReviewFound } from './kanban-review-found.js';
import { stateWords } from './kanban-runs.js';
import { isMuted } from './kanban-set-aside.js';
import { WayBack, WentBack } from './kanban-went-back-view.js';
import { askedWords } from './kanban-wishes.js';
import { h, useMemo, useState } from './preact.js';
import { tr, trOf, trWith } from './translate.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-parts.js').IconName} IconName */
/** @typedef {import('./kanban-entries.js').What} What */
/** @typedef {import('./kanban-entries.js').Edit} Edit */
/** @typedef {import('./kanban-steps.js').StepText} StepText */
/** @typedef {import('./kanban-steps.js').WordPicture} WordPicture */

/** How a helper stands, in words. @typedef {{ words: string, atWork: boolean, bad: boolean }} HelperState */

/**
 * What the entries are drawn with.
 * @typedef {object} Drawing
 * @property {Date} now
 * @property {boolean} working whether the agent whose steps they are is at work
 * @property {boolean} waits whether the run waits for an answer to what it asked
 * @property {Map<number, boolean>} folds which entries a person opened and closed, by their numbers
 * @property {() => void} onUnfold
 * @property {(end: import('./kanban-steps.js').HelperEnd | null, helper?: string) => HelperState} helperState
 *   how a helper stands; its name is needed while nothing told how it ended
 * @property {(helper: string) => import('./kanban-references.js').Link} linkTo the steps of a helper
 * @property {import('./kanban-references.js').Link | null} linkToCommands where the commands of the run's
 *   machine are changed; `null` when that takes its files
 * @property {(path: string) => import('./kanban-references.js').Link | null} linkToFile all the run changed in a file
 * @property {(output: number) => import('./kanban-references.js').Link} linkToOutput all a program of the run printed
 * @property {(key: string) => string} pictureAt the address of a picture that the viewer showed the agent
 * @property {number | null} at the entry a person went to, by its number
 * @property {import('./kanban-findings-view.js').Picks | null} picks the findings chosen for the agent;
 *   `null` while none can go to it
 * @property {(() => void) | null} askReview asks for a review; `null` while none can be asked for
 * @property {ReadonlyMap<number, import('./kanban-set-aside.js').Aside>} aside the steps the agent goes on without
 * @property {ReadonlyMap<number, import('./kanban-turns.js').Place>} places where the run can go back to now, by
 *   the numbers of the steps that say so
 * @property {(place: import('./kanban-turns.js').Place) => void} goBack
 * @property {import('./kanban-parts.js').Open} open
 */

/**
 * An entry of one kind, as its view is given it.
 * @template {What['kind']} K
 * @typedef {{ seq: number, at: Date, what: import('./kanban-entries.js').WhatOf<K>, drawing: Drawing }} Props
 */

/** @param {StepText} text */
const isEmpty = ({ start, leftOut }) => start.trim() === '' && leftOut === 0;

/** @param {string} text */
const typed = (text) => [{ text, link: null }];

/**
 * What a person or an agent wrote, with what is missing from it named. A block of code that the cut goes
 * through is code after it too.
 * @param {{ text: StepText, open: import('./kanban-parts.js').Open }} props
 */
function Words({ text, open }) {
  const [above, below] = useMemo(() => {
    const start = formatted(typed(text.leftOut === 0 ? text.start.trimEnd() : text.start));
    return [start.blocks, formatted(typed(text.end.trimEnd()), start.fence).blocks];
  }, [text]);
  return h(
    'div',
    { class: 'fmt entry__words' },
    ...blocksOf(above, open),
    ...(text.leftOut === 0 ? [] : [h('p', { class: 'cut' }, cutText(text.leftOut)), ...blocksOf(below, open)]),
  );
}

/**
 * A picture drawn small, or its name where it does not come: the server keeps it for a while only.
 * @param {{ picture: WordPicture, href: string }} props
 */
function SmallPicture({ picture: { name }, href }) {
  const [lacking, setLacking] = useState(false);
  return h(
    'a',
    { class: 'shot', href, target: '_blank', rel: 'noopener', title: name },
    lacking
      ? h('span', { class: 'shot__name' }, name)
      : h('img', { src: href, alt: name, width: 104, height: 72, loading: 'lazy', draggable: false, onError: () => setLacking(true) }),
  );
}

/**
 * The pictures that go to an agent with words, in a row; each opens in a tab of its own.
 * @param {{ pictures: readonly WordPicture[], at: (key: string) => string }} props `at` is the address of one
 */
export const WordPictures = ({ pictures, at }) => (pictures.length === 0 ? null : h(
  'ul',
  { class: 'shots', 'aria-label': tr('Pictures') },
  pictures.map((picture) => h('li', { key: picture.key }, h(SmallPicture, { picture, href: at(picture.key) }))),
));

/**
 * What is asked for together with words, under them.
 * @param {{ asked: import('./kanban-wishes.js').AskedFor, class: string }} props
 */
export const WishLine = ({ asked, class: kind }) => {
  const words = askedWords(asked);
  return words === '' ? null : h('p', { class: kind }, words);
};

/** What a program printed. @param {{ text: StepText, label: string }} props */
const Printed = ({ text, label }) => h(
  'pre',
  { class: 'out mono', tabIndex: 0, role: 'group', 'aria-label': label },
  text.leftOut === 0 ? text.start.trimEnd() : [text.start, h('span', { class: 'cut' }, cutText(text.leftOut)), text.end.trimEnd()],
);

/** The class of a line of a change, by the sign it starts with. @type {Readonly<Record<string, string>>} */
const LINES = Object.freeze({ '+': 'is-add', '-': 'is-del', '@': 'is-hunk' });

/** @param {string} text */
const patchLines = (text) => text.trimEnd().split('\n')
  .map((line, at) => h('span', { key: at, class: LINES[line.charAt(0)] }, line));

/** What became of a file, in one word. @type {Readonly<Record<Edit['change'], string>>} */
const CHANGE = Object.freeze({ added: tr('added'), changed: tr('changed'), deleted: tr('deleted') });

/** What became of a file, in a sentence with its name. */
const BECAME = Object.freeze({
  added: (/** @type {Children} */ file) => trWith('{file} was added.', { file }),
  changed: (/** @type {Children} */ file) => trWith('{file} was changed.', { file }),
  deleted: (/** @type {Children} */ file) => trWith('{file} was deleted.', { file }),
});

/** The change made to a file. @param {{ edit: Edit, drawing: Drawing }} props */
function Patch({ edit: { path, change, diff }, drawing }) {
  return diff === null || isEmpty(diff)
    ? h('p', { class: 'faint' }, BECAME[change](h(FileName, { path, drawing })))
    : [h('p', { class: 'faint' }, h(FileName, { path, drawing })), h(
      'pre',
      { class: 'out out--patch mono', tabIndex: 0, role: 'group', 'aria-label': tr('The change of {path}', { path }) },
      patchLines(diff.start),
      diff.leftOut === 0 ? null : [h('span', { class: 'cut' }, cutText(diff.leftOut)), patchLines(diff.end)],
    )];
}

/** How much the changes of files add and take away. @param {{ edits: readonly Edit[] }} props */
function Changed({ edits }) {
  const counts = edits.map(({ diff }) => (diff === null ? null : linesChanged(diff)));
  const known = counts.filter((one) => one !== null);
  const added = known.reduce((sum, one) => sum + one.added, 0);
  const removed = known.reduce((sum, one) => sum + one.removed, 0);
  return known.length === 0 || known.length < counts.length
    ? null
    : h('span', { class: 'entry__end' }, h('span', { class: 'is-added' }, `+${added}`), ' ', h('span', { class: 'is-removed' }, `−${removed}`));
}

/** How a check ended, with its name. @param {Children} check @param {boolean} passed @param {boolean} hadToFail */
function checkWords(check, passed, hadToFail) {
  if (hadToFail) {
    return passed ? trWith('{check} failed, as it had to', { check }) : trWith('{check} passed, though it had to fail', { check });
  }
  return passed ? trWith('{check} passed', { check }) : trWith('{check} did not pass', { check });
}

/**
 * An entry that is one line, and the rest of it under that line for whoever opens it. One that is or comes
 * to be `unfolded` is open until a person closes it.
 * @param {{ seq: number, drawing: Drawing, line: Children, class?: string, unfolded?: boolean, children: Children }} props
 */
function Fold({ seq, drawing: { folds, onUnfold }, line, class: kind = '', unfolded = false, children }) {
  const [chosen, setChosen] = useState(() => folds.get(seq));
  const open = chosen ?? unfolded;
  return h(
    'details',
    { class: `entry entry--fold ${kind}`, open },
    h('summary', {
      onClick: (/** @type {MouseEvent} */ event) => {
        event.preventDefault();
        folds.set(seq, !open);
        setChosen(!open);
        if (!open) {
          onUnfold();
        }
      },
    }, h(Icon, { name: 'chevron' }), line),
    open ? h('div', { class: 'entry__in' }, children) : null,
  );
}

/** An entry with nothing under its line. @param {{ line: Children, class?: string }} props */
const Line = ({ line, class: kind = '' }) => h('p', { class: `entry entry--line ${kind}` }, line);

/** @type {Readonly<Record<import('./kanban-steps.js').ToolKind, IconName>>} */
const SIGNS = Object.freeze({ read: 'eye', search: 'find', edit: 'pen', run: 'shell', web: 'globe', other: 'tool' });

/**
 * How a call ended, or that it goes on.
 * @param {{ call: import('./kanban-entries.js').Call, at: Date, working: boolean }} props
 */
function Outcome({ call, at, working }) {
  const { answer, ended, edits } = call;
  if (ended === null) {
    return h('span', { class: 'entry__end' }, working && isUnderWay(call) ? tr('running') : tr('did not finish'));
  }
  if (answer !== null && answer.refused !== null) {
    return h('span', { class: 'entry__end is-bad' }, tr('Not allowed'));
  }
  if (answer?.failed === true) {
    return h('span', { class: 'entry__end is-bad' }, answer.exit === null ? tr('failed') : tr('failed · exit {exit}', { exit: answer.exit }));
  }
  const took = lengthText(ended.getTime() - at.getTime());
  return [h(Changed, { edits }), took === null ? null : h('span', { class: 'entry__end' }, took)];
}

/** @param {Props<'call'>} props */
function CallEntry({ seq, at, what, drawing }) {
  const { tool, does, title, input, answer, edits } = what;
  const line = [
    h(Icon, { name: SIGNS[does] }),
    h('span', { class: `entry__what${does === 'other' || does === 'web' ? '' : ' mono'}` }, does === 'other' ? `${tool}: ${title}` : title),
    h(Outcome, { call: what, at, working: drawing.working }),
    h(At, { at, now: drawing.now }),
  ];
  const printed = answer !== null && !isEmpty(answer.output) ? answer.output : null;
  const refused = answer?.refused ?? null;
  const why = refused === null ? [] : refusalWords(refused, drawing.linkToCommands);
  return why.length === 0 && input === null && printed === null && edits.length === 0
    ? h(Line, { line })
    : h(Fold, {
      seq,
      drawing,
      line,
      unfolded: refused === 'can_allow',
      children: [
        why.length === 0 ? null : h('p', { class: 'hint' }, h(Linked, { text: why, open: drawing.open })),
        input === null ? null : h(Printed, { text: input, label: tr('What it was given') }),
        edits.map((edit, place) => h(Patch, { key: place, edit, drawing })),
        printed === null || (edits.length > 0 && answer?.failed === false) ? null : h(Printed, { text: printed, label: tr('What it printed') }),
      ],
    });
}

/** @type {Readonly<Record<import('./kanban-steps.js').PlanState, { sign: string, words: string }>>} */
const PLANNED = Object.freeze({
  waiting: { sign: '○', words: '' },
  doing: { sign: '◐', words: `, ${tr('under way')}` },
  done: { sign: '✓', words: `, ${trOf('a step of a plan', 'done')}` },
});

/**
 * How each kind of entry is drawn.
 * @type {{ [K in What['kind']]: (props: Props<K>) => Children }}
 */
const VIEWS = {
  state: ({ at, what: { state, round, program }, drawing: { now } }) => {
    const by = program === null ? null : h('span', { class: 'faint' }, program);
    return state === 'implementing'
      ? h('h3', { class: 'round' }, tr('Round {round}', { round }), by, h(At, { at, now }))
      : h('p', { class: 'entry entry--state' }, stateWords(state), by, h(At, { at, now }));
  },
  said: ({ at, what: { text }, drawing: { now, open } }) => h('div', { class: 'entry' }, h(Words, { text, open }), h(At, { at, now })),
  review: ({ seq, at, what: { review, asked }, drawing }) => h(ReviewFound, { seq, at, review, asked, drawing }),
  not_reviewed: ({ at, what: { why, asked }, drawing }) => h(NotReviewed, { at, why, asked, drawing }),
  thought: ({ seq, at, what: { text, tookMs }, drawing }) => {
    const took = tookMs === null ? null : lengthText(tookMs);
    const line = [
      h(Icon, { name: 'think' }),
      h('span', { class: 'entry__what' }, took === null ? tr('Thought') : tr('Thought for {took}', { took })),
      h(At, { at, now: drawing.now }),
    ];
    return text === null ? h(Line, { line }) : h(Fold, { seq, drawing, line, children: h(Words, { text, open: drawing.open }) });
  },
  plan: ({ seq, at, what: { entries }, drawing }) => h(Fold, {
    seq,
    drawing,
    unfolded: true,
    line: [
      h('span', { class: 'entry__what' }, tr('Plan · {done} of {count} done', { done: entries.filter(({ state }) => state === 'done').length, count: entries.length })),
      h(At, { at, now: drawing.now }),
    ],
    children: h('ul', { class: 'plan' }, entries.map(({ text, state }, place) => h(
      'li',
      { key: place, class: `plan--${state}` },
      h('span', { 'aria-hidden': 'true' }, PLANNED[state].sign),
      h('span', {}, text, h(Hidden, { children: PLANNED[state].words })),
    ))),
  }),
  call: CallEntry,
  edit: ({ seq, at, what: { edit }, drawing }) => {
    const line = [
      h(Icon, { name: 'pen' }),
      edit.diff === null ? h(FileName, { path: edit.path, drawing }) : h('span', { class: 'entry__what mono' }, edit.path),
      edit.diff === null ? h('span', { class: 'entry__end' }, CHANGE[edit.change]) : h(Changed, { edits: [edit] }),
      h(At, { at, now: drawing.now }),
    ];
    return edit.diff === null ? h(Line, { line }) : h(Fold, { seq, drawing, line, children: h(Patch, { edit, drawing }) });
  },
  helper: ({ at, what: { helper, role, title, end }, drawing: { now, helperState, linkTo, open } }) => {
    const { words, atWork, bad } = helperState(end?.state ?? null, helper);
    return h(
      'div',
      { class: 'entry entry--helper' },
      h('div', { class: 'entry__head' }, h('span', { class: 'faint' }, tr('Helper · {role}', { role })), h(At, { at, now })),
      h(
        'p',
        { class: 'helper' },
        h(Anchor, { link: linkTo(helper), open, class: 'helper__name', children: title }),
        h('span', { class: `state${bad ? ' is-bad' : ''}` }, atWork ? h('i', { class: 's s--working' }) : null, words),
      ),
      end === null || end.summary === null || isEmpty(end.summary) ? null : h('p', { class: 'helper__said' }, end.summary.start.trim()),
    );
  },
  task: ({ at, what: { text }, drawing: { now, open } }) => h(Box, { name: tr('Task'), at, now, children: h(Words, { text, open }) }),
  result: ({ at, what: { state, text }, drawing: { now, helperState, open } }) => h(Box, {
    name: state === 'done' ? tr('Its answer') : helperState(state).words,
    at,
    now,
    children: text === null || isEmpty(text) ? null : h(Words, { text, open }),
  }),
  check: ({ seq, at, what: { name, passed, hadToFail, output, whole }, drawing }) => {
    const line = [
      h(Icon, { name: passed ? 'check' : 'shell' }),
      h('span', { class: 'entry__what' }, checkWords(h('b', {}, name), passed, hadToFail)),
      h(At, { at, now: drawing.now }),
    ];
    const kind = passed ? 'entry--passed' : 'entry--failed';
    return isEmpty(output)
      ? h(Line, { line, class: kind })
      : h(Fold, {
        seq,
        drawing,
        line,
        class: kind,
        unfolded: !passed,
        children: [
          h(Printed, { text: output, label: tr('What {name} printed', { name }) }),
          whole === null ? null : h(Anchor, { link: drawing.linkToOutput(whole), open: drawing.open, class: 'mini', children: tr('All it printed') }),
        ],
      });
  },
  asked: ({ at, what: { text }, drawing: { now, waits, open } }) => h(Box, {
    name: tr('The agent asked'),
    at,
    now,
    children: [h(Words, { text, open }), waits ? h('a', { class: 'btn btn--pri', href: '/ui/questions' }, tr('Answer it')) : null],
  }),
  told: ({ at, what: { text, pictures, wish, forReviewer, back }, drawing: { now, open, pictureAt } }) => h(Box, {
    name: forReviewer === null ? tr('You said') : tr('You asked for a review'),
    at,
    now,
    class: 'entry--told',
    children: [h(Words, { text, open }), h(WordPictures, { pictures, at: pictureAt }), h(WishLine, { asked: { wish, forReviewer, back }, class: 'hint' })],
  }),
  went_back: WentBack,
  cut: () => h('p', { class: 'entry entry--note' }, tr('The agent broke off here, and the run started it again.')),
  lost: () => h('p', { class: 'entry entry--note' }, tr('Some steps before this point were not written down.')),
};

/**
 * An entry of a session.
 * @template {What['kind']} K
 * @param {Props<K>} props
 */
export function EntryView(props) {
  /** @type {(props: Props<K>) => Children} */
  const view = VIEWS[props.what.kind];
  const { seq, at, what, drawing } = props;
  return h(
    'div',
    { class: `step${drawing.at === seq ? ' is-here' : ''}${isMuted(drawing.aside.get(seq)) ? ' dim' : ''}`, 'data-seq': String(seq) },
    h(view, props),
    what.kind === 'went_back' ? null : h(WayBack, { seq, at, drawing }),
  );
}
