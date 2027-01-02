// @ts-check
/** The candidates of a person's machines, above the proposals of the project. */

import { ageText } from './age-text.js';
import { AskFirst } from './ask-first.js';
import { CheckForm } from './candidate-check-form.js';
import { canCheckAt, scenariosOf } from './candidate-choice.js';
import { Command } from './candidate-command.js';
import { Report, StepButtons, shortOf } from './candidate-report-view.js';
import { rowsOf } from './candidate-rows.js';
import { stepsOf } from './candidate-steps.js';
import { SendButton } from './connection-view.js';
import { ToRun } from './kanban-claim-agents.js';
import { LISTEN, tooOld } from './kanban-control.js';
import { h } from './preact.js';
import { tr, trOf, trWith } from './translate.js';

/** @typedef {import('./candidate-desk.js').DeskState} DeskState */
/** @typedef {DeskState['places'][number]} PlaceState */
/** @typedef {import('./candidate-rows.js').Row} Row */
/** @typedef {import('./candidate-steps.js').Step} Step */

/** A step that the person is asked about before it is sent. @typedef {{ place: string, host: string, row: Row, step: Step, asks: NonNullable<Step['asks']> }} Question */

/**
 * What a person can do here.
 * @typedef {object} Actions
 * @property {(place: string, row: Row) => void} toggle opens the report of a row, or closes it
 * @property {(place: PlaceState, row: Row, step: Step) => void} take
 * @property {(ask: string) => void} repeat
 * @property {(key: string) => void} putAway takes away how the process under this key ended
 * @property {(ask: string) => void} drop takes away what is said of this ask
 * @property {(place?: string) => void} again
 * @property {(place: string, candidate: string) => void} reread asks for the report once more
 * @property {() => void} agree
 * @property {() => void} leave closes the question
 * @property {(place: PlaceState) => void} openCheck opens the form that has changes checked together
 * @property {(place: string, check: import('./candidate-rows.js').CheckOf) => string} check sends it, and answers the id of the ask
 * @property {(key: string) => void} began closes the form, and goes to the row of what was begun
 * @property {() => void} leaveCheck
 */

/** The form that has changes checked together, while it is open. @typedef {{ opensAt: PlaceState, starts: import('./candidate-check-changes.js').Starts }} Checking */

/** The file of a checkout that says how its changes are joined and checked. */
const SCENARIO_FILE = '.git/yw/release.toml';

/** @type {Readonly<Record<Row['state']['tone'], string>>} */
const TAGS = Object.freeze({ plain: 'tag', busy: 'tag tag--review', bad: 'tag tag--bad', warn: 'tag tag--warn' });

/** @type {Readonly<Record<Question['asks'], (question: Question) => { title: string, send: string, ends: boolean, says: string }>>} */
const QUESTIONS = Object.freeze({
  tell: ({ row: { title } }) => ({
    title: tr('Tell the items of {name}?', { name: title }),
    send: tr('Tell the items'),
    ends: false,
    says: tr('A note goes on the work item of each change that breaks it. Everybody in the project reads it, and it holds the commands of the checks.'),
  }),
  remove: ({ row: { title }, host }) => ({
    title: tr('Remove {name}?', { name: title }),
    send: trOf('a candidate', 'Remove'),
    ends: true,
    says: tr('{host} deletes its record of this candidate and what its checks printed. No branch changes.', { host }),
  }),
});

/** @param {{ question: Question, actions: Actions }} props */
function AskedFirst({ question, actions }) {
  const { title, send, ends, says } = QUESTIONS[question.asks](question);
  return h(AskFirst, { title, send, ends, making: { busy: false, why: '' }, submit: actions.agree, close: actions.leave, children: h('p', {}, says) });
}

/** The id of the title of a row, by its candidate or by the key of what has none yet. @param {string} row */
export const rowId = (row) => `candidate-${row}`;

/** @param {{ press: () => void }} props */
const PutAway = ({ press }) => [' ', h('button', { type: 'button', class: 'btn btn--small', onClick: press }, trOf('what is said', 'Put away'))];

/** What is said in a row. @param {{ notes: Row['notes'], actions: Actions }} props */
const Notes = ({ notes, actions }) => h('div', { class: 'candidate-desk__says', role: 'status' }, notes.map(({ lead, words, repeats, putsAway, drops }) => h(
  'p',
  { key: `${lead} ${words ?? ''} ${repeats ?? putsAway ?? drops ?? ''}` },
  words === null ? lead : [lead, ' ', h('span', { class: 'candidate__words' }, words)],
  repeats === null ? null : [' ', h(SendButton, { type: 'button', class: 'btn btn--small', onClick: () => actions.repeat(repeats) }, tr('Try again'))],
  putsAway === null ? null : h(PutAway, { press: () => actions.putAway(putsAway) }),
  drops === null ? null : h(PutAway, { press: () => actions.drop(drops) }),
)));

/** @param {{ place: PlaceState, row: Row, state: DeskState, now: Date, copies: boolean, actions: Actions }} props */
function Candidate({ place, row, state, now, copies, actions }) {
  const { candidate } = row;
  const isOpen = candidate !== null && state.opened?.candidate === candidate && state.opened.place === place.id;
  const seat = candidate === null ? undefined : state.reports.get(place.id)?.get(candidate);
  const steps = stepsOf(row, seat?.report ?? null);
  const take = (/** @type {Step} */ step) => actions.take(place, row, step);
  const inside = `candidate-report-${row.id}`;
  return h(
    'li',
    {},
    h(
      'div',
      { class: 'row row--candidate', 'data-open': isOpen ? '' : undefined },
      h(
        'div',
        {},
        candidate === null
          ? h('span', { class: 'row__t', id: rowId(row.id), tabIndex: -1, title: row.title }, row.title)
          : h('button', { type: 'button', class: 'row__t', id: rowId(candidate), title: row.title, 'aria-expanded': isOpen ? 'true' : 'false', 'aria-controls': isOpen ? inside : undefined, onClick: () => actions.toggle(place.id, row) }, row.title),
        row.standing === 'nameless' ? null : h('div', { class: 'row__m' }, h('span', { class: 'mono' }, shortOf(row.id))),
      ),
      h('div', { class: 'row__e' }, h('span', { class: TAGS[row.state.tone] }, row.state.words), row.at === null ? null : h('span', { class: 'age' }, ageText(row.at, now))),
    ),
    h(Notes, { notes: row.notes, actions }),
    candidate === null ? h('div', { class: 'candidate-desk__in' }, h(StepButtons, { steps, isAsked: row.isAsked, take })) : null,
    isOpen
      ? h('div', { class: 'candidate-desk__in candidate-desk__report', id: inside }, h(Report, { row, host: place.host, seat, steps, now, copies, take, again: () => actions.reread(place.id, candidate) }))
      : null,
  );
}

/** Opens the form that has changes checked together. @param {{ place: PlaceState, size: string, actions: Actions }} props */
const CheckButton = ({ place, size, actions }) => h('button', { type: 'button', class: size, onClick: () => actions.openCheck(place) }, tr('Check changes together…'));

/** Why no changes can be checked from here, where the file of the checkout names no way to. @param {{ scenarios: import('./candidate-scenarios.js').Scenarios }} props */
function NoScenario({ scenarios }) {
  if (scenarios.is === 'unusable') {
    return h('p', {}, tr('The file of candidates there cannot be used:'), ' ', h('span', { class: 'candidate__words' }, scenarios.why));
  }
  const file = h('span', { class: 'mono' }, SCENARIO_FILE);
  return h(
    'p',
    {},
    scenarios.is === 'no_file'
      ? trWith('To check changes together from here, the checkout needs the file {file}, which says how.', { file })
      : trWith('The file {file} there names no scenario to check changes by.', { file }),
    ' ',
    h('a', { class: 'lnk lnk--named', href: '/ui/help/candidates' }, tr('What a candidate is')),
  );
}

/** What stands over the rows of a place. @param {{ place: PlaceState, actions: Actions }} props */
function Standing({ place: { id, host, standing, here, why }, actions }) {
  const again = h('button', { type: 'button', class: 'btn btn--small', onClick: () => actions.again(id) }, tr('Ask again'));
  const isSilent = standing === 'silent';
  return h(
    'div',
    { class: 'candidate-desk__place', role: 'status' },
    standing === 'asking' ? h('p', {}, tr('Asking {host}…', { host })) : null,
    isSilent ? h('p', {}, tr('{host} did not answer.', { host }), ' ', again) : null,
    standing === 'refused' ? h('p', {}, why, ' ', again) : null,
    here === null || scenariosOf(here).length > 0 ? null : h(NoScenario, { scenarios: here.scenarios }),
    here?.isBusyInTerminal === true ? h('p', {}, tr('A command in the terminal of {host} is at work on the candidates.', { host })) : null,
  );
}

/** The rows of a place, and whether nothing was checked there. @param {PlaceState} place @param {DeskState} state @param {(key: string) => boolean} isPutAway */
function drawnOf(place, state, isPutAway) {
  const { here, host } = place;
  const reports = new Map([...state.reports.get(place.id) ?? []].flatMap(([candidate, { report }]) => (report === null ? [] : [/** @type {const} */ ([candidate, report])])));
  const rows = here === null ? [] : rowsOf({ here, host, proposals: state.proposals, asks: state.asks.filter((ask) => ask.place === place.id), isPutAway, reports });
  return { place, rows, isEmpty: here !== null && here.kept.length === 0 && rows.length === 0 && place.standing === 'told' };
}

/** @param {ReturnType<typeof drawnOf> & { isOnly: boolean, isFirst: boolean, state: DeskState, now: Date, copies: boolean, actions: Actions }} props `isFirst`: whether the first check is begun from here */
function PlaceRows({ place, rows, isEmpty, isOnly, isFirst, state, now, copies, actions }) {
  const { here, label } = place;
  return h(
    'section',
    { 'aria-label': isOnly ? undefined : label, class: 'candidate-desk__of' },
    isOnly ? null : h('h3', { class: 'candidate-desk__name' }, label),
    h(Standing, { place, actions }),
    isEmpty
      ? h('div', { class: 'candidate-desk__place candidate-desk__empty' }, h('p', {}, tr('Nothing was checked here yet.')), isFirst ? h(CheckButton, { place, size: 'btn btn--pri', actions }) : null)
      : null,
    rows.length === 0 ? null : h('ul', { class: 'candidate-desk__rows' }, rows.map((row) => h(Candidate, { key: row.id, place, row, state, now, copies, actions }))),
    here?.hasMore === true ? h('div', { class: 'candidate-desk__place candidate-desk__older' }, h('p', {}, tr('Older ones:')), h(Command, { command: 'yw candidate list', copies })) : null,
  );
}

/** What is said where none of the person's machines listens. */
const Nobody = () => h('p', { class: 'candidate-desk__place candidate-desk__nobody' }, tr('None of your machines listens.'), h(ToRun, { remedy: { words: tr('To have one listen, run in its checkout:'), command: LISTEN } }), '. ', h('a', { class: 'lnk lnk--named', href: '/ui/help/machines' }, tr('How a machine listens')));

/**
 * @param {{
 *   state: DeskState,
 *   question: Question | null,
 *   checking: Checking | null,
 *   isPutAway: (key: string) => boolean,
 *   now: Date,
 *   copies: boolean,
 *   actions: Actions,
 * }} props `copies`: whether the browser lets the page write to the clipboard
 */
export function CandidateDeskView({ state, question, checking, isPutAway, now, copies, actions }) {
  const { control, places, tooOld: old, closed } = state;
  const [only] = places;
  const isOnly = places.length === 1;
  // Its picks stay where the last machine that listens has left.
  const form = checking === null || closed !== null ? null : h(CheckForm, {
    key: 'check',
    places,
    opensAt: checking.opensAt,
    asks: state.asks,
    starts: checking.starts,
    check: actions.check,
    began: actions.began,
    leave: actions.leaveCheck,
  });
  if (form === null && control === 'reading' && places.length === 0) {
    return null;
  }
  if (control === 'shown' && places.length === 0 && old.length === 0) {
    return form === null ? h(Nobody, {}) : h('section', { 'aria-labelledby': 'candidate-desk' }, form, h(Nobody, { key: 'nobody' }));
  }
  const hosts = [...new Map(old.map((machine) => [machine.host, machine])).values()];
  const drawn = places.map((place) => drawnOf(place, state, isPutAway));
  // One button opens the form, which asks where. It stands in the place itself until something was checked.
  const opensAt = places.find(canCheckAt);
  const isFirst = drawn.every(({ place, isEmpty }) => !canCheckAt(place) || isEmpty);
  return h(
    'section',
    { 'aria-labelledby': 'candidate-desk' },
    form,
    question === null ? null : h(AskedFirst, { key: 'question', question, actions }),
    h('div', { key: 'title', class: 'grp' }, h('h2', { id: 'candidate-desk', tabIndex: -1 }, tr('On your machines')), isOnly && only !== undefined ? h('span', { class: 'r' }, only.label) : null, closed !== null || isFirst || opensAt === undefined ? null : h(CheckButton, { place: opensAt, size: 'btn btn--small', actions })),
    closed === null ? null : h('p', { key: 'closed', class: 'candidate-desk__place', role: 'status' }, closed),
    control === 'failed' ? h('p', { key: 'failed', class: 'candidate-desk__place', role: 'status' }, tr('Which of your machines listen is not known now.'), ' ', h('button', { type: 'button', class: 'btn btn--small', onClick: () => actions.again() }, tr('Ask again'))) : null,
    hosts.map((machine) => h('p', { key: `old ${machine.host}`, class: 'candidate-desk__place' }, tooOld(machine))),
    closed === null ? drawn.map((one) => h(PlaceRows, { key: one.place.id, ...one, isOnly, isFirst: isFirst && one.place === opensAt, state, now, copies, actions })) : null,
  );
}
