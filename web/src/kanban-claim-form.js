// @ts-check
/**
 * The form of a claim: who works on the item — the person, or their agents on one of their machines —
 * what the item tells those agents to do, the areas nobody else may edit meanwhile, and what claiming
 * the item brings with it.
 */

import { NOT_KNOWN } from './kanban-control.js';
import { Field, Stops } from './kanban-form-parts.js';
import { isReferenced, plain } from './kanban-references.js';
import { UNCHOSEN, claimOf, outOfReach, settle, startOffer, startStops } from './kanban-start.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-cards.js').TakenArea} TakenArea */
/** @typedef {import('./kanban-start.js').Offer} Offer */
/** @typedef {import('./kanban-start.js').Chosen} Chosen */

/**
 * What is said of an area the claim does not simply get.
 * @type {Readonly<Record<import('./kanban-cards.js').Way, (taken: TakenArea, me: string) => string>>}
 */
const SAYS = Object.freeze({
  held: ({ holder, ticket }) => `held by ${holder.handle} for ${ticket.label}`,
  waited: (taken, me) => `${claimOf(taken, me)} already waits for it`,
  handed_over: ({ holder }) => `${holder.handle} holds it for clean-up; your claim waits until they hand it over`,
});

/**
 * An area to tick. One another member holds is out of reach, unless they hold it for clean-up: then
 * the claim waits until they hand it over, unless another waits for it already. An agent's run always
 * takes the areas its item names, so those stay ticked.
 * @param {{ area: string, taken: TakenArea | null, me: string, fixed: boolean, ticked: boolean, onTick: (ticked: boolean) => void }} props
 */
function AreaChoice({ area, taken, me, fixed, ticked, onTick }) {
  const blocked = taken !== null && outOfReach(taken, me);
  return h(
    'label',
    { class: 'check' },
    h('input', {
      type: 'checkbox',
      name: 'area',
      value: area,
      checked: !blocked && (fixed || ticked),
      disabled: blocked || fixed,
      onChange: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLInputElement) {
          onTick(currentTarget.checked);
        }
      },
    }),
    h('span', { class: 'mono' }, area),
    taken === null ? null : h('span', { class: 'faint' }, SAYS[taken.way](taken, me)),
    fixed && taken === null ? h('span', { class: 'faint' }, 'the item names it, so agents take it') : null,
  );
}

/**
 * What to run on a machine so that it can be chosen, after the words that say why it cannot.
 * @param {{ remedy: import('./kanban-start.js').Remedy | null }} props
 */
const ToRun = ({ remedy }) => (remedy === null
  ? null
  : [` ${remedy.words} `, h('span', { class: 'mono run__command' }, remedy.command)]);

/** The id of why agents cannot be chosen. */
const OBSTACLE_ID = 'kb-agents-why';

/**
 * Who works on the item. Agents that cannot be chosen are out of reach, with the reason under them;
 * once chosen they stay chosen, and the form then says what stands in their way. A focus that is on
 * one of the two goes to the one the form chooses, so that the keyboard goes on from there.
 * @param {{ offer: Offer, chosen: Chosen, choose: (chosen: Chosen) => void }} props
 */
function WhoWorks({ offer: { obstacle, known }, chosen, choose }) {
  const box = useRef(/** @type {HTMLElement | null} */ (null));
  useLayoutEffect(() => {
    const now = box.current?.querySelector('input:checked');
    if (now instanceof HTMLElement && box.current?.contains(document.activeElement)) {
      now.focus();
    }
  }, [chosen.who]);
  /** @param {{ who: import('./kanban-start.js').Who, title: string, note: string, disabled: boolean }} props */
  const mode = ({ who, title, note, disabled }) => h(
    'label',
    { class: 'choice', key: who },
    h('input', {
      type: 'radio',
      name: 'who',
      value: who,
      checked: chosen.who === who,
      disabled,
      onChange: () => choose({ ...chosen, who }),
    }),
    h('span', {}, h('b', {}, title), h('small', {}, note)),
  );
  return h(
    'fieldset',
    { ref: box, class: 'choices', ...(obstacle === null ? {} : { 'aria-describedby': OBSTACLE_ID }) },
    h('legend', {}, 'Who works on it'),
    mode({
      who: 'agents',
      title: 'My agents',
      note: 'A run on your machine claims the item, does the work and opens the pull request.',
      disabled: obstacle !== null && chosen.who !== 'agents',
    }),
    obstacle === null
      ? null
      : h('p', { class: 'hint', id: OBSTACLE_ID, 'aria-busy': known ? undefined : 'true' }, obstacle.words, h(ToRun, { remedy: obstacle.remedy })),
    mode({
      who: 'me',
      title: 'I do',
      note: 'You hold the item and its areas until you release it or its pull request merges.',
      disabled: false,
    }),
  );
}

/**
 * The machines that listen, for the agents to work on. One that does not fit is out of reach and says
 * why.
 * @param {{ machines: Offer['machines'], chosen: Chosen, choose: (chosen: Chosen) => void }} props
 */
const Machines = ({ machines, chosen, choose }) => h(
  'fieldset',
  { class: 'choices' },
  h('legend', {}, 'On which machine'),
  machines.map(({ machine, fits, note, remedy }) => h(
    'label',
    { class: 'choice', key: machine.listener },
    h('input', {
      type: 'radio',
      name: 'listener',
      value: machine.listener,
      checked: fits && chosen.who === 'agents' && chosen.machine?.listener === machine.listener,
      disabled: !fits || chosen.who !== 'agents',
      onChange: () => choose({ ...chosen, machine }),
    }),
    h('span', {}, h('b', {}, `${machine.host} · ${machine.repository}`), note === null ? null : h('small', {}, note, h(ToRun, { remedy }))),
  )),
);

/** The branch the agents work from, where it is not the one their machine's settings name. */
const BaseBranch = () => h(Field, {
  id: 'kb-base',
  label: 'Base branch',
  hint: 'They work from it, and their pull request goes to it. Leave it empty for the one the run settings on that machine name.',
  children: h('input', {
    class: 'input mono',
    id: 'kb-base',
    name: 'base',
    maxLength: 255,
    autocomplete: 'off',
    autocapitalize: 'off',
    spellcheck: false,
    'aria-describedby': 'kb-base-hint',
  }),
});

/** The id of the heading over what the item says. */
const BRIEF_ID = 'kb-brief';

/**
 * What the item says to do, which the agents work by, and the name of what was read for the request.
 * @param {{ brief: import('./kanban-brief.js').Brief }} props
 */
const WhatItSays = ({ brief: { item } }) => (item === null ? null : h(
  'section',
  { class: 'brief', 'aria-labelledby': BRIEF_ID },
  h('h3', { id: BRIEF_ID }, 'What your agents will work by'),
  item.summary === null
    ? h('p', { class: 'hint' }, `Nobody described it yet, so they have its title${item.files.length === 0 ? '' : ' and its files'} only.`)
    : h('p', { class: 'brief__text', tabIndex: 0 }, plain(item.summary)),
  item.files.length === 0
    ? null
    : h('p', { class: 'brief__files' }, `They read its ${item.files.length === 1 ? 'file' : `${item.files.length} files`} too: `, item.files.map(({ id, name }, at) => [at === 0 ? '' : ', ', h('span', { class: 'brief__file', key: id }, name)])),
  h('input', { type: 'hidden', name: 'seen', value: item.digest }),
));

/**
 * The fields of a claim. What was chosen and ticked stays while the machines and the board change
 * under the open form. The form knows no machine before it has looked for them itself: which listened
 * before it was opened says nothing of now. Agents work by the item as it was read for this form, so
 * for them its title and its areas are those of that read too, whatever the board shows.
 * @param {import('./kanban-dialog.js').BodyProps} props
 * @returns {import('./kanban-dialog.js').Fields}
 */
export function useClaim({ board, card, control, looked, brief }) {
  const { me, taken, choices } = board;
  const [picked, choose] = useState(/** @type {Chosen} */ (UNCHOSEN));
  const [added, setAdded] = useState(/** @type {readonly string[]} */ ([]));
  const [unticked, setUnticked] = useState(/** @type {readonly string[]} */ ([]));
  const says = brief.item;
  const offer = startOffer({
    control: looked ? control : NOT_KNOWN,
    brief,
    card,
    board,
    added: added.filter((area) => !unticked.includes(area)),
  });
  const chosen = settle(picked, offer);
  useLayoutEffect(() => choose(chosen), [chosen.who, chosen.machine?.listener]);

  const agents = chosen.who === 'agents';
  const stops = startStops(chosen, offer, brief.status);
  const given = agents ? says : null;
  const likely = (given ?? card)?.areas.map((area) => area.full) ?? [];
  const listed = [...likely, ...added.filter((area) => !likely.includes(area))];
  const others = choices.areas.filter((area) => !listed.includes(area));
  const fields = [
    h(WhoWorks, { offer, chosen, choose }),
    offer.machines.length > 0 && (agents || offer.machines.every(({ fits }) => !fits))
      ? h(Machines, { machines: offer.machines, chosen, choose })
      : null,
    agents ? h(BaseBranch, {}) : null,
    agents ? h(WhatItSays, { brief }) : null,
    h(
      'fieldset',
      { class: 'choices' },
      h('legend', {}, 'Areas nobody else may edit meanwhile'),
      listed.map((area) => h(AreaChoice, {
        key: area,
        area,
        me,
        taken: taken.find((one) => one.area === area) ?? null,
        fixed: agents && likely.includes(area),
        ticked: !unticked.includes(area),
        onTick: (ticked) => setUnticked(ticked ? unticked.filter((one) => one !== area) : [...unticked, area]),
      })),
      others.length === 0 ? null : h(
        'select',
        {
          class: 'input',
          'aria-label': 'Add an area',
          onChange: (/** @type {Event} */ { currentTarget }) => {
            if (currentTarget instanceof HTMLSelectElement && currentTarget.value !== '') {
              setAdded([...added, currentTarget.value]);
              currentTarget.value = '';
            }
          },
        },
        h('option', { value: '' }, 'Add an area…'),
        others.map((area) => h('option', { key: area, value: area }, area)),
      ),
    ),
    h(
      'p',
      { class: 'hint' },
      'When nothing is heard of the work for long, the claim goes silent and others can take it over.',
      choices.tracker !== null && card !== null && !isReferenced(card.ticket)
        ? ' An issue with its title and description opens in the tracker.'
        : null,
    ),
    h(Stops, { why: stops }),
  ];
  return { fields, stops, ...(given === null ? {} : { title: plain(given.title) }) };
}
