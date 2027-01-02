// @ts-check
/** What came of checking a candidate, under its row: the verdict, what was printed, what can be done, the facts. */

import { Command } from './candidate-command.js';
import { leftOutWords, listed, outcomeWords, printedTitle, triedWords } from './candidate-facts.js';
import { namesOf } from './candidate-names.js';
import { verdictOf } from './candidate-verdict.js';
import { SendButton } from './connection-view.js';
import { Block, When } from './kanban-parts.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr, trCount, trOf } from './translate.js';

/** @typedef {import('./candidate-report.js').CandidateReport} CandidateReport */
/** @typedef {import('./candidate-report.js').Printed} Printed */
/** @typedef {import('./candidate-rows.js').Row} Row */
/** @typedef {import('./candidate-steps.js').Step} Step */

/** How many digits of a name of a commit, or of a candidate, are shown. */
const SHORT = 12;

/** The beginning of a long name. @param {string} whole */
export const shortOf = (whole) => whole.slice(0, SHORT);

/** @param {{ whole: string }} props */
const Commit = ({ whole }) => h('span', { class: 'mono', title: whole }, shortOf(whole));

/** What can be done, the step that is called for first. While a machine is asked for one, none is sent. @param {{ steps: import('./candidate-steps.js').Steps, isAsked: boolean, take: (step: Step) => void }} props */
export function StepButtons({ steps: { primary, others }, isAsked, take }) {
  const all = primary === null ? others : [primary, ...others];
  return all.length === 0 ? null : h('div', { class: 'acts candidate-desk__steps' }, all.map((step) => h(SendButton, {
    key: step.id,
    type: 'button',
    class: step === primary ? 'btn btn--pri' : 'btn',
    'aria-disabled': isAsked ? 'true' : undefined,
    onClick: () => {
      if (!isAsked) {
        take(step);
      }
    },
  }, step.words)));
}

/** @type {Readonly<Record<ReturnType<typeof verdictOf>['tone'], string>>} */
const CALLOUTS = Object.freeze({ plain: 'callout callout--plain', bad: 'callout callout--bad', warn: 'callout' });

/** @param {{ report: CandidateReport, standing: Row['standing'] }} props */
function Came({ report, standing }) {
  const { tone, first, more } = verdictOf(report, standing);
  return h('div', { class: CALLOUTS[tone] }, h('p', {}, tone === 'plain' ? first : h('b', {}, first)), more.length === 0 ? null : h('ul', { class: 'candidate-desk__more' }, more.map((words) => h('li', { key: words }, words))));
}

/** One end of what was printed, scrolled to where it ends. @param {{ printed: Printed, copies: boolean }} props */
function PrintedEnd({ printed, copies }) {
  const box = useRef(/** @type {HTMLPreElement | null} */ (null));
  const { tail, how, file } = printed;
  useLayoutEffect(() => {
    if (box.current !== null) {
      box.current.scrollTop = box.current.scrollHeight;
    }
  }, [tail]);
  const title = printedTitle(printed);
  return h(Block, { title, count: how, children: [
    tail === '' ? h('p', { class: 'dim' }, tr('It printed nothing.')) : h('pre', { ref: box, class: 'candidate-desk__printed', tabIndex: 0, 'aria-label': title }, tail),
    h('p', { class: 'hint' }, tr('All of it is in this file on the machine:')),
    h(Command, { command: file, copies }),
  ] });
}

/** A fold that draws what is in it once it is opened, so that what is scrolled to its end has a height by then. @param {{ summary: string, children: import('./preact.js').ComponentChildren }} props */
function Fold({ summary, children }) {
  const [isOpen, setOpen] = useState(false);
  return h(
    'details',
    {
      class: 'more-facts',
      onToggle: (/** @type {Event} */ { currentTarget }) => setOpen(currentTarget instanceof HTMLDetailsElement && currentTarget.open),
    },
    h('summary', {}, summary),
    isOpen ? h('div', { class: 'more-facts__fields' }, children) : null,
  );
}

/** @param {{ printed: readonly Printed[], copies: boolean }} props */
function AllPrinted({ printed: [first, ...others], copies }) {
  return first === undefined ? null : [
    h(PrintedEnd, { key: 'first', printed: first, copies }),
    others.length === 0 ? null : h(Fold, { key: 'others', summary: trCount('What 1 more check printed', 'What {count} more checks printed', others.length), children: others.map((one) => h(PrintedEnd, { key: `${one.trial} ${one.step}`, printed: one, copies })) }),
  ];
}

/** @param {{ report: CandidateReport }} props */
const Changes = ({ report: { changes } }) => h(Block, { title: trOf('a candidate', 'Changes'), count: String(changes.length), children: [
  h('ol', { class: 'rowlist' }, changes.map(({ name, revision, title, item }, place) => h(
    'li',
    { key: place, class: 'candidate__change' },
    h('b', {}, name),
    h('span', { class: 'r' }, h(Commit, { whole: revision })),
    title === '' && item === null ? null : h('span', { class: 'candidate__about' }, title, item === null ? null : [' ', h('span', { class: 'mono' }, item)]),
  ))),
] });

/** @param {{ report: CandidateReport }} props */
function Needs({ report }) {
  const { first, more } = report.needs;
  return first.length === 0 ? null : h(Block, { title: tr('Which change needs which'), children: [
    h('ul', { class: 'rowlist' }, first.map(({ change, needs, knownFrom }) => h('li', { key: `${change} ${needs}`, class: 'candidate__change' }, h('span', {}, tr('{change} needs {other}', { change: namesOf(report, [change]), other: namesOf(report, [needs]) })), h('span', { class: 'candidate__about' }, knownFrom)))),
    more === 0 ? null : h('p', { class: 'dim' }, trCount('and {count} more', 'and {count} more', more)),
  ] });
}

/** What is known of the items that wait for others. @type {Readonly<Record<CandidateReport['blockers'], string | null>>} */
const BLOCKERS = Object.freeze({
  all: null,
  no_items: tr('No change names a work item, so nothing is known of what blocks them.'),
  some: tr('Of some changes it is not known what blocks their work items.'),
});

/** @param {{ report: CandidateReport }} props */
function LeftOut({ report }) {
  const { leftOut: { first, more }, inBase } = report;
  return first.length === 0 && inBase.first.length === 0 ? null : h(Block, { title: tr('Not among them'), children: [
    first.length === 0 ? null : h('ul', { class: 'rowlist' }, first.map((left) => h('li', { key: left.name }, h('span', { class: 'row__name' }, tr('Left out: {change}', { change: leftOutWords(left, report) }))))),
    more === 0 ? null : h('p', { class: 'dim' }, trCount('and {count} more', 'and {count} more', more)),
    inBase.first.length === 0 ? null : h('p', {}, tr('In the base already: {changes}.', { changes: listed(inBase) })),
  ] });
}

/** @param {{ report: CandidateReport }} props */
function Trials({ report }) {
  const { trials, earlierTrials } = report;
  return trials.length === 0 ? null : h(Block, { title: tr('Trials'), count: String(trials.length + earlierTrials), children: [
    earlierTrials === 0 ? null : h('p', { class: 'dim' }, trCount('1 earlier one is not shown.', '{count} earlier ones are not shown.', earlierTrials)),
    h('ol', { class: 'rowlist' }, trials.map((trial) => h('li', { key: trial.number, class: 'candidate__change' }, h('span', { class: 'mono' }, trial.number), h('span', { class: 'row__name' }, triedWords(trial, report)), h('span', { class: 'candidate__about' }, outcomeWords(trial, report))))),
  ] });
}

/** The facts, for whoever wants to know how it was found. @param {{ report: CandidateReport, now: Date, copies: boolean }} props */
function Facts({ report, now, copies }) {
  const { base, commit, checkedBy, machine, triedAt, reproduce, candidate } = report;
  const blocked = BLOCKERS[report.blockers];
  return h(Fold, { summary: tr('The changes, the trials and how to see it by hand'), children: [
    h(
      'dl',
      { class: 'kv' },
      h('dt', {}, tr('Base')),
      h('dd', {}, h('span', {}, base.name), h(Commit, { whole: base.commit })),
      commit === null ? null : [h('dt', { key: 'joined' }, tr('Joined commit')), h('dd', { key: 'commit' }, h(Commit, { whole: commit }))],
      checkedBy.first.length === 0 ? null : [h('dt', { key: 'by' }, tr('Checks')), h('dd', { key: 'checks' }, listed(checkedBy))],
      h('dt', {}, tr('Machine')),
      h('dd', {}, h('span', {}, machine.name), h('span', { class: 'faint' }, `${machine.system} · ${machine.git}`)),
      triedAt === null ? null : [h('dt', { key: 'tried' }, tr('Last trial')), h('dd', { key: 'at' }, h(When, { at: triedAt, now, age: true }))],
    ),
    h(Changes, { report }),
    h(LeftOut, { report }),
    h(Needs, { report }),
    blocked === null ? null : h('p', { class: 'dim' }, blocked),
    h(Trials, { report }),
    reproduce.length === 0 ? null : h(Block, { title: tr('To see it by hand'), children: [h('p', { class: 'hint' }, tr('At the top of a checkout:')), h('pre', { class: 'candidate-desk__printed', tabIndex: 0, 'aria-label': tr('To see it by hand') }, reproduce.join('\n'))] }),
    h('p', { class: 'hint' }, tr('The whole report, in the terminal of the machine:')),
    h(Command, { command: `yw candidate report ${shortOf(candidate)}`, copies }),
  ] });
}

/**
 * @param {{
 *   row: Row,
 *   host: string,
 *   seat: import('./candidate-reports.js').ReportSeat | undefined,
 *   steps: import('./candidate-steps.js').Steps,
 *   now: Date,
 *   copies: boolean,
 *   take: (step: Step) => void,
 *   again: () => void,
 * }} props
 */
export function Report({ row, host, seat, steps, now, copies, take, again }) {
  const report = seat?.report ?? null;
  const isAsked = seat === undefined || seat.standing === 'asking';
  return [
    h('p', { key: 'status', role: 'status', class: 'candidate-desk__status' }, report === null && isAsked ? tr('Asking {host} what came of it…', { host }) : null, seat?.standing === 'failed' ? [seat.why, ' ', h('button', { type: 'button', class: 'btn btn--small', onClick: again }, tr('Ask again'))] : null),
    report === null ? null : h(Came, { key: 'came', report, standing: row.standing }),
    report === null ? null : h(AllPrinted, { key: 'printed', printed: report.printed, copies }),
    row.standing === 'passed' && !row.mayBeProposed && !row.isProposed ? h('p', { key: 'why' }, tr('It cannot be proposed: the file it was made by names no way to publish it.')) : null,
    report === null && isAsked ? null : h(StepButtons, { key: 'steps', steps, isAsked: row.isAsked, take }),
    report === null ? null : h(Facts, { key: 'facts', report, now, copies }),
  ];
}
