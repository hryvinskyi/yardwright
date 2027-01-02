// @ts-check
/**
 * The form in which a person has changes checked together: at which place, by which scenario, and which changes. It
 * names what the machine lacks for that before anything is sent, and stays as it was filled until the check began.
 */

import { progressOf } from './candidate-asked.js';
import { PickedByHand, takesNames } from './candidate-check-changes.js';
import { areNamed, bodyOf, canCheckAt, choiceAt, lackingOf, scenarioOf, scenariosOf, stopsOf } from './candidate-choice.js';
import { scenarioFacts } from './candidate-scenario-facts.js';
import { ChoiceRows } from './kanban-choice-rows.js';
import { FormDialog } from './kanban-form-dialog.js';
import { Field, Stops } from './kanban-form-parts.js';
import { Lock, Refusal } from './kanban-form-sending.js';
import { saidOn } from './kanban-starts.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr, trCount, trWith } from './translate.js';

/** @typedef {import('./candidate-choice.js').Choice} Choice */
/** @typedef {import('./candidate-desk.js').DeskState['places'][number]} PlaceState */
/** @typedef {import('./candidate-scenarios.js').Scenario} Scenario */
/** @typedef {import('./candidate-report.js').Some<string>} Names */

/** @param {{ places: readonly PlaceState[], chosen: string, turnTo: (place: PlaceState) => void }} props */
const Where = ({ places, chosen, turnTo }) => h(Field, {
  id: 'check-place',
  label: tr('Where'),
  children: h(
    'select',
    {
      class: 'input',
      id: 'check-place',
      onChange: (/** @type {Event} */ { currentTarget }) => {
        const to = currentTarget instanceof HTMLSelectElement ? places.find(({ id }) => id === currentTarget.value) : undefined;
        if (to !== undefined) {
          turnTo(to);
        }
      },
    },
    places.map(({ id, label }) => h('option', { key: id, value: id, selected: id === chosen }, label)),
  ),
});

/** The scenario to check by; told where there is no other one. @param {{ place: PlaceState, scenario: Scenario | null, choose: (name: string) => void }} props */
function ByWhich({ place: { here }, scenario, choose }) {
  const all = scenariosOf(here);
  if (all.length === 1 && scenario !== null) {
    return h('p', { class: 'candidate-check__scenario' }, tr('By the scenario {name}: {facts}', { name: scenario.name, facts: scenarioFacts(scenario) }));
  }
  const more = here?.scenarios.is === 'told' ? here.scenarios.more : 0;
  return h(ChoiceRows, {
    legend: tr('By which scenario'),
    name: 'scenario',
    hint: more === 0 ? null : trCount('The file names 1 more, which is not here.', 'The file names {count} more, which are not here.', more),
    rows: all.map((one) => ({ value: one.name, title: one.name, says: [scenarioFacts(one)], out: false, on: one === scenario, choose: () => choose(one.name) })),
  });
}

/** Names of variables in a sentence. @param {Names} names */
const variables = ({ first, more }) => [
  ...first.flatMap((name, at) => [at === 0 ? null : ', ', h('span', { class: 'mono', key: name }, name)]),
  more === 0 ? null : ` ${trCount('and {count} more', 'and {count} more', more)}`,
];

/** What the listener lacks. Its place stays, so that it is announced when it comes. @param {{ lacks: ReturnType<typeof lackingOf>, host: string }} props */
function Lacking({ lacks: { checks, changes }, host }) {
  const isOne = (/** @type {Names} */ { first, more }) => first.length + more === 1;
  return h('div', { class: 'candidate-check__lacks', role: 'status' }, checks.first.length + changes.first.length === 0 ? null : h(
    'div',
    { class: 'callout' },
    checks.first.length === 0 ? null : h('p', {}, isOne(checks)
      ? trWith('The checks take {variables}, and yw on {host} does not have it. A check that needs it fails, and the changes are blamed for that.', { variables: variables(checks), host })
      : trWith('The checks take {variables}, and yw on {host} does not have them. A check that needs one of them fails, and the changes are blamed for that.', { variables: variables(checks), host })),
    changes.first.length === 0 ? null : h('p', {}, isOne(changes)
      ? trWith('The command that lists the changes takes {variables}, and yw on {host} does not have it. If the command needs it, it fails and nothing is checked.', { variables: variables(changes), host })
      : trWith('The command that lists the changes takes {variables}, and yw on {host} does not have them. If the command needs one of them, it fails and nothing is checked.', { variables: variables(changes), host })),
    h('p', {}, tr('To change that, end the listening there and start it again in a terminal where this is set.')),
  ));
}

/**
 * @param {{
 *   places: readonly PlaceState[],
 *   opensAt: PlaceState,
 *   asks: import('./candidate-desk.js').DeskState['asks'],
 *   starts: import('./candidate-check-changes.js').Starts,
 *   check: (place: string, check: import('./candidate-rows.js').CheckOf) => string,
 *   began: (key: string) => void,
 *   leave: () => void,
 * }} props `opensAt` is the one it opens at, `check` sends the ask and answers its id, and `began` hears
 *   that the machine has begun it
 */
export function CheckForm({ places, opensAt, asks, starts, check, began, leave }) {
  const [choice, setChoice] = useState(() => choiceAt(opensAt));
  const [sent, setSent] = useState(/** @type {string | null} */ (null));
  const shown = places.find(({ id }) => id === choice.place);
  const last = useRef(opensAt);
  last.current = shown ?? last.current;
  const place = last.current;
  const offered = places.filter((one) => canCheckAt(one) || one.id === place.id);
  const { here, host } = place;
  const scenario = scenarioOf(choice, here);
  const isByHand = scenario !== null && areNamed(choice, scenario);
  const stops = shown === undefined ? tr('No checkout listens there now.') : stopsOf(choice, here);
  const on = place.checkouts[0] ?? null;
  const known = saidOn(on, starts.known());
  const progress = progressOf(asks.find(({ id }) => id === sent), shown ?? { standing: 'silent', listens: false, host });
  const isGoing = progress.is === 'going';
  const isOfField = progress.is === 'refused' && progress.isOfNames && isByHand && takesNames(known, choice);
  const why = progress.is === 'refused' || progress.is === 'unknown' ? progress.why : '';
  const begun = progress.is === 'begun' ? progress.key : null;
  useLayoutEffect(() => {
    if (begun !== null) {
      began(begun);
    }
  }, [begun]);
  const told = useRef(/** @type {HTMLDivElement | null} */ (null));
  // The dialog gives the focus to its first field once the fields are open again, far from what is told here.
  useLayoutEffect(() => {
    if (isOfField) {
      document.getElementById('check-branch')?.focus();
    } else if (why !== '') {
      const send = told.current?.closest('form')?.querySelector('button[type="submit"]');
      if (send instanceof HTMLElement) {
        send.focus({ preventScroll: true });
      }
      told.current?.scrollIntoView({ block: 'nearest' });
    }
  }, [isOfField, why]);

  /** What was sent before is another check than the one that is chosen now. @param {Choice} next */
  const change = (next) => {
    setChoice(next);
    setSent(null);
  };
  const close = isGoing ? () => {} : leave;
  return h(FormDialog, {
    title: tr('Check changes together'),
    wide: true,
    send: tr('Check them'),
    busy: isGoing,
    stops: isGoing ? null : stops,
    stays: isGoing,
    close,
    putAway: { words: tr('Cancel'), run: close },
    submit: () => {
      if (scenario !== null && !isGoing) {
        setSent(check(place.id, bodyOf(choice, scenario)));
      }
    },
    children: [
      h(Lock, {
        key: 'fields',
        busy: isGoing,
        children: [
          offered.length < 2 ? null : h(Where, { key: 'where', places: offered, chosen: place.id, turnTo: (to) => change(choiceAt(to)) }),
          h(ByWhich, { key: 'scenario', place, scenario, choose: (name) => change({ ...choice, scenario: name }) }),
          scenario?.listsChanges !== true ? null : h(ChoiceRows, {
            key: 'way',
            legend: tr('Which changes'),
            name: 'changes',
            rows: [
              { value: 'listed', title: tr('Those that the project lists'), says: [], out: false, on: !isByHand, choose: () => change({ ...choice, isByHand: false }) },
              { value: 'branches', title: tr('These ones'), says: [], out: false, on: isByHand, choose: () => change({ ...choice, isByHand: true }) },
            ],
          }),
          !isByHand || on === null ? null : h(PickedByHand, {
            key: `changes ${place.id}`, choice, change, on, known, starts, hasTitle: !scenario.listsChanges, why: isOfField ? why : null,
          }),
        ],
      }),
      scenario === null ? null : h(Lacking, { key: 'lacks', lacks: lackingOf(choice, scenario), host }),
      h(Stops, { key: 'stops', why: isGoing ? null : stops }),
      h('div', { key: 'why', ref: told, class: 'candidate-check__why' }, h(Refusal, { why: isOfField ? '' : why })),
    ],
  });
}
