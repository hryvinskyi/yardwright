// @ts-check
/** The candidates of a person's machines, above the proposals of the project. */

import { ageText } from './age-text.js';
import { AskFirst } from './ask-first.js';
import { Command } from './candidate-command.js';
import { Report, StepButtons, shortOf } from './candidate-report-view.js';
import { rowsOf } from './candidate-rows.js';
import { stepsOf } from './candidate-steps.js';
import { SendButton } from './connection-view.js';
import { ToRun } from './kanban-claim-agents.js';
import { LISTEN, tooOld } from './kanban-control.js';
import { h } from './preact.js';
import { tr, trOf } from './translate.js';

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
 * @property {(key: string) => void} putAway
 * @property {(place?: string) => void} again
 * @property {(place: string, candidate: string) => void} reread asks for the report once more
 * @property {() => void} agree
 * @property {() => void} leave closes the question
 */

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

/** What is said in a row. @param {{ notes: Row['notes'], actions: Actions }} props */
const Notes = ({ notes, actions }) => h('div', { class: 'candidate-desk__says', role: 'status' }, notes.map(({ lead, words, repeats, putsAway }) => h(
  'p',
  { key: `${lead} ${words ?? ''} ${repeats ?? putsAway ?? ''}` },
  words === null ? lead : [lead, ' ', h('span', { class: 'candidate__words' }, words)],
  repeats === null ? null : [' ', h(SendButton, { type: 'button', class: 'btn btn--small', onClick: () => actions.repeat(repeats) }, tr('Try again'))],
  putsAway === null ? null : [' ', h('button', { type: 'button', class: 'btn btn--small', onClick: () => actions.putAway(putsAway) }, trOf('what is said', 'Put away'))],
)));

/** @param {{ place: PlaceState, row: Row, state: DeskState, now: Date, copies: boolean, actions: Actions }} props */
function Candidate({ place, row, state, now, copies, actions }) {
  const { candidate } = row;
  const isOpen = candidate !== null && state.opened?.candidate === candidate && state.opened.place === place.id;
  const seat = candidate === null ? undefined : state.reports.get(candidate);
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
          ? h('span', { class: 'row__t', title: row.title }, row.title)
          : h('button', { type: 'button', class: 'row__t', id: `candidate-${candidate}`, title: row.title, 'aria-expanded': isOpen ? 'true' : 'false', 'aria-controls': isOpen ? inside : undefined, onClick: () => actions.toggle(place.id, row) }, row.title),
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
    here?.scenarios.is === 'unusable' ? h('p', {}, tr('The file of candidates there cannot be used:'), ' ', h('span', { class: 'candidate__words' }, here.scenarios.why)) : null,
    here?.isBusyInTerminal === true ? h('p', {}, tr('A command in the terminal of {host} is at work on the candidates.', { host })) : null,
  );
}

/** @param {{ place: PlaceState, isOnly: boolean, state: DeskState, isPutAway: (key: string) => boolean, now: Date, copies: boolean, actions: Actions }} props */
function PlaceRows({ place, isOnly, state, isPutAway, now, copies, actions }) {
  const { here, host, label } = place;
  const reports = new Map([...state.reports].flatMap(([candidate, { report }]) => (report === null ? [] : [/** @type {const} */ ([candidate, report])])));
  const rows = here === null ? [] : rowsOf({ here, host, proposals: state.proposals, asks: state.asks.filter((ask) => ask.place === place.id), isPutAway, reports });
  const isEmpty = here !== null && here.kept.length === 0 && rows.length === 0 && place.standing === 'told';
  return h(
    'section',
    { 'aria-label': isOnly ? undefined : label, class: 'candidate-desk__of' },
    isOnly ? null : h('h3', { class: 'candidate-desk__name' }, label),
    h(Standing, { place, actions }),
    isEmpty ? h('div', { class: 'candidate-desk__place' }, h('p', {}, tr('Nothing was checked here yet.'), h(ToRun, { remedy: { words: tr('To check changes together, run there:'), command: 'yw candidate check <scenario>' } }))) : null,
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
 *   isPutAway: (key: string) => boolean,
 *   now: Date,
 *   copies: boolean,
 *   actions: Actions,
 * }} props `copies`: whether the browser lets the page write to the clipboard
 */
export function CandidateDeskView({ state, question, isPutAway, now, copies, actions }) {
  const { control, places, tooOld: old, closed } = state;
  const [only] = places;
  const isOnly = places.length === 1;
  if (control === 'reading' && places.length === 0) {
    return null;
  }
  if (control === 'shown' && places.length === 0 && old.length === 0) {
    return h(Nobody, {});
  }
  const hosts = [...new Map(old.map((machine) => [machine.host, machine])).values()];
  return h(
    'section',
    { 'aria-labelledby': 'candidate-desk' },
    question === null ? null : h(AskedFirst, { key: 'question', question, actions }),
    h('div', { key: 'title', class: 'grp' }, h('h2', { id: 'candidate-desk', tabIndex: -1 }, tr('On your machines')), isOnly && only !== undefined ? h('span', { class: 'r' }, only.label) : null),
    closed === null ? null : h('p', { key: 'closed', class: 'candidate-desk__place', role: 'status' }, closed),
    control === 'failed' ? h('p', { key: 'failed', class: 'candidate-desk__place', role: 'status' }, tr('Which of your machines listen is not known now.'), ' ', h('button', { type: 'button', class: 'btn btn--small', onClick: () => actions.again() }, tr('Ask again'))) : null,
    hosts.map((machine) => h('p', { key: `old ${machine.host}`, class: 'candidate-desk__place' }, tooOld(machine))),
    closed === null ? places.map((place) => h(PlaceRows, { key: place.id, place, isOnly, state, isPutAway, now, copies, actions })) : null,
  );
}
