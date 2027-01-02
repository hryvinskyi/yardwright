// @ts-check
/** What is open for a machine in the settings while the person reads and changes its pipelines. */

import { isFocusLost } from './focus-lost.js';
import { Lock, Refusal } from './kanban-form-sending.js';
import { Told } from './machine-form-view.js';
import { Changes, Versions } from './machine-pipelines-draft.js';
import { stopOf } from './machine-pipelines-form.js';
import { Graph } from './machine-pipelines-graph.js';
import { PipelineList } from './machine-pipelines-list.js';
import { needsCode } from './machine-pipelines-looks.js';
import { Steps } from './machine-pipelines-steps.js';
import { FAULTS } from './machine-pipelines-words.js';
import { NotOpen, SealedForm, SealedWhy, obstacleOf, obstaclesOf } from './machine-sealed-view.js';
import { TextBox } from './machine-setup-fields.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./machine-pipelines-desk.js').PipelinesDesk} PipelinesDesk */
/** @typedef {import('./machine-pipelines-desk.js').Card} Card */
/** @typedef {import('./machine-pipelines-form.js').View} View */

/** An open description whose form the machine told. @typedef {Extract<Card, { kind: 'open' }> & { card: Extract<import('./machine-pipelines-desk.js').FormCard, { kind: 'form' }> }} OpenForm */

const OBSTACLES = obstaclesOf({
  what: tr('pipelines'),
  file: '.git/yw/pipelines',
  own: {
    unusable: { words: tr('The pipelines there cannot be read.'), remedy: { words: tr('This says what is wrong:'), command: 'yw run pipelines' } },
    not_there: { words: tr('The machine has it no more. Look at the pipelines again.'), remedy: null },
    too_long: { words: tr('This is too long to be told here. Look at it on the machine.'), remedy: null },
  },
});

/** @type {readonly { view: View, words: string }[]} */
const VIEWS = Object.freeze([{ view: 'graph', words: tr('Graph') }, { view: 'steps', words: tr('Steps') }, { view: 'text', words: tr('Text') }]);

/**
 * In which way the description is shown.
 * @param {{ listener: string, view: View, canChange: boolean, isCodeAsked: boolean, desk: PipelinesDesk }} props `isCodeAsked` is
 *   whether the code of the machine is asked for beside the description
 */
function Ways({ listener, view, canChange, isCodeAsked, desk }) {
  const element = useRef(/** @type {HTMLDivElement | null} */ (null));
  // The field of the code is gone with the focus once the code is sent.
  useLayoutEffect(() => {
    if (!isCodeAsked && isFocusLost()) {
      element.current?.querySelector('button')?.focus();
    }
  }, [isCodeAsked]);
  return h('div', { class: 'seg pipe__views', role: 'group', 'aria-label': tr('How it is shown'), ref: element }, VIEWS.filter((one) => canChange || one.view !== 'steps').map((one) => h('button', {
    key: one.view,
    type: 'button',
    'aria-pressed': one.view === view ? 'true' : 'false',
    disabled: !desk.canSee(listener, one.view),
    onClick: () => desk.see(listener, one.view),
  }, one.words)));
}

/** What is said while something is read that takes the place of what the form says. @param {number | string} taking */
const takingSaid = (taking) => (typeof taking === 'number'
  ? tr('Reading version {number} from the machine…', { number: String(taking) })
  : tr('Reading {name} from the machine, to begin as a copy of it…', { name: taking }));

/**
 * Whether a run can follow what is typed.
 * @param {{ open: OpenForm, again: (() => void) | null }} props `again` asks the machine once more where it said nothing,
 *   `null` while its code is asked for, which does the same
 */
const Verdict = ({ open: { card: { busy, form }, look, taking }, again }) => {
  const { looked, isCurrent, why } = look;
  if (taking !== null) {
    return h('p', { class: 'pipe__verdict hint', role: 'status' }, takingSaid(taking));
  }
  if (why !== null) {
    return h('div', { class: 'pipe__verdict', role: 'status' }, h('p', {}, tr('The machine did not say what this would be.'), ' ', h(Told, { obstacle: OBSTACLES.now[why] })), again === null ? null : h('button', { type: 'button', class: 'btn btn--small', onClick: again }, tr('Ask again')));
  }
  const stop = stopOf(form);
  if (stop !== null) {
    // The machine would take what the field lacks for something else.
    return h('p', { class: 'pipe__verdict field-error', role: 'status' }, tr('No run can follow this yet: {why}', { why: FAULTS[stop.field] }));
  }
  const unfit = looked?.reads.unfit ?? null;
  return h('p', { class: `pipe__verdict${isCurrent && unfit !== null ? ' field-error' : ' hint'}`, role: 'status' }, busy !== null ? null : !isCurrent
    ? tr('Checking on the machine…')
    : unfit === null ? tr('A run can follow this.') : tr('No run can follow this: {why}', { why: unfit }));
};

/**
 * The description as the person looks at it, and what would become of the file. Nothing is typed into it while
 * something is read that takes the place of what it says.
 * @param {{ id: string, listener: string, open: OpenForm, desk: PipelinesDesk, isCodeAsked: boolean, again: (() => void) | null }} props
 */
const Description = ({ id, listener, open, desk, isCodeAsked, again }) => {
  const { card: { form, unsaved }, look: { looked, isCurrent, why }, taking, untaken } = open;
  const { standing, typed } = form;
  const { canChange } = standing;
  const filling = {
    id,
    typed,
    standing,
    says: new Map(),
    refused: unsaved?.is === 'field' ? unsaved : null,
    type: (/** @type {(now: typeof typed) => typeof typed} */ change) => desk.type(listener, change),
  };
  const plan = (looked ?? standing).reads.plan;
  return h(Lock, { busy: taking !== null, children: [
    h(Ways, { key: 'views', listener, view: typed.view, canChange, isCodeAsked, desk }),
    h(Verdict, { key: 'verdict', open, again }),
    typed.view === 'graph' ? h('div', { key: 'graph', class: `setup__group${isCurrent || looked === null ? '' : ' pipe__old'}` }, plan === null
      ? h('p', {}, tr('There is nothing to draw until a run can follow it.'))
      : h(Graph, { drawn: filling, plan, tried: looked?.tried ?? null })) : null,
    typed.view === 'steps' ? h(Steps, { key: 'steps', filling }) : null,
    typed.view === 'text' ? h('div', { key: 'text', class: 'setup__words pipe__text' }, h(TextBox, {
      filling, place: 'text', named: { 'aria-label': tr('The text of the file') }, value: typed.text, isLong: true, isMono: true, isFixed: !canChange,
      type: (value) => filling.type((now) => ({ ...now, text: value })),
    })) : null,
    canChange && looked !== null && why === null ? h(Changes, { key: 'changes', changes: looked.changes }) : null,
    untaken === null ? null : h('p', { key: 'untaken', class: 'field-error', role: 'alert' }, typeof untaken === 'number'
      ? tr('Version {number} could not be read from the machine.', { number: String(untaken) })
      : tr('{name} could not be read from the machine, so this begins with no steps.', { name: untaken })),
    canChange ? h(Versions, {
      key: 'versions', versions: standing.versions, taking,
      take: (version) => {
        desk.take(listener, version).catch((error) => console.error('yw: a version of a pipeline could not be read', error));
      },
    }) : null,
  ] });
};

/** Why the description was not saved. @param {{ id: string, listener: string, view: View, unsaved: NonNullable<OpenForm['card']['unsaved']>, desk: PipelinesDesk }} props */
const Why = ({ id, listener, view, unsaved, desk }) => {
  switch (unsaved.is) {
    case 'unfit':
      return h(Refusal, { why: tr('Not saved. No run could follow it: {why}', { why: unsaved.why }) });
    case 'moved':
      return h(Refusal, { why: tr('Not saved. The file changed after you opened it. Above is what saving yours would change in it now: look it over, then save again.') });
    default:
      return h(SealedWhy, { id, listener, desk, unsaved, isShown: view === 'steps', obstacle: obstacleOf(OBSTACLES, unsaved), whys: {} });
  }
};

/**
 * A description that is open. Where the machine has another code by now, the code is asked for above it, and what is
 * typed stays in sight.
 * @param {{ id: string, listener: string, open: OpenForm, desk: PipelinesDesk }} props
 */
function OpenPipeline({ id, listener, open, desk }) {
  const [isPutOff, putOff] = useState(false);
  const { name, card, look } = open;
  const { form: { standing, typed }, unsaved } = card;
  // A form of which nobody knows whether it was saved asks for the code by its buttons.
  const needs = needsCode(look.why) && unsaved?.is !== 'unknown';
  const isCodeAsked = needs && !isPutOff;
  const again = needs ? () => putOff(false) : () => desk.lookAgain(listener);
  const inside = h(Description, { id, listener, open, desk, isCodeAsked, again: isCodeAsked ? null : again });
  return [
    isCodeAsked ? h(NotOpen, {
      key: 'code',
      id: `${id}-look`,
      listener,
      desk: { code: desk.code, typeCode: desk.typeCode, again: async () => desk.lookAgain(listener), close: () => putOff(true) },
      card: { kind: 'closed', why: 'not_opened' },
      obstacle: null,
      waits: '',
    }) : null,
    standing.canChange ? h(SealedForm, {
      key: 'form',
      id,
      listener,
      desk,
      label: tr('Pipeline {name}', { name }),
      says: tr('Kept in .git/yw/pipelines/{name}.toml of that checkout. Its commands run there as you. A change holds for the runs that begin next; those at work keep the pipeline they began with.', { name }),
      card,
      refused: unsaved?.is === 'field' ? unsaved : null,
      isNewToOlder: false,
      why: unsaved === null ? null : h(Why, { id, listener, view: typed.view, unsaved, desk }),
      children: [h('h4', { key: 'name', class: 'pipe__title mono' }, name), inside],
    }) : h(
      'section',
      { key: 'form', class: 'setup', 'aria-label': tr('Pipeline {name}', { name }) },
      h('h4', { class: 'pipe__title mono' }, name),
      h('p', { class: 'hint' }, tr('This is the usual pipeline, and it stays as it is. To have another order of steps, begin a new one as a copy of it.')),
      inside,
      h('div', { class: 'acts' }, h('button', { type: 'button', class: 'btn', onClick: () => desk.close(listener) }, tr('Back'))),
    ),
  ];
}

/**
 * What is open for the pipelines of a machine.
 * @param {{ id: string, listener: string, card: Card, desk: PipelinesDesk }} props
 */
export const MachinePipelines = ({ id, listener, card, desk }) => {
  if (card.kind === 'listed') {
    return h(PipelineList, { key: 'list', id, listener, card, desk });
  }
  const open = card.kind === 'open' ? card.card : card;
  if (card.kind === 'open' && card.card.kind === 'form') {
    return h(OpenPipeline, { key: card.name, id, listener, open: { ...card, card: card.card }, desk });
  }
  return open.kind === 'form' ? null : h(NotOpen, {
    key: 'not-open',
    id,
    listener,
    desk,
    card: open,
    obstacle: open.kind === 'reading' ? null : OBSTACLES.now[open.why],
    waits: tr('Asking the machine for its pipelines…'),
  });
};
