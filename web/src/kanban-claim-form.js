// @ts-check
/**
 * The form of a claim: who works on the item — the person, or their agents on one of their machines,
 * which agents, by which pipeline and from where — what the item tells those agents to do, the areas nobody else may edit
 * meanwhile, and what claiming the item brings with it.
 */

import { Machines, ToRun, WhichAgents, WhichPipeline } from './kanban-claim-agents.js';
import { NOT_KNOWN } from './kanban-control.js';
import { Stops } from './kanban-form-parts.js';
import { Formatted } from './kanban-parts.js';
import { isReferenced, plain } from './kanban-references.js';
import { useBeginning, useStartFrom } from './kanban-start-from.js';
import { goneFrom, settleLike } from './kanban-start-like.js';
import { claimOf, heldAlready, outOfReach, startOffer, takesOver } from './kanban-start.js';
import { UNCHOSEN, startStops } from './kanban-start-choice.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-cards.js').TakenArea} TakenArea */
/** @typedef {import('./kanban-start.js').Offer} Offer */
/** @typedef {import('./kanban-start-choice.js').Chosen} Chosen */

/**
 * What is said of an area the claim does not simply get.
 * @type {Readonly<Record<import('./kanban-cards.js').Way, (taken: TakenArea, me: string) => string>>}
 */
const SAYS = Object.freeze({
  held: ({ holder, ticket }) => tr('held by {handle} for {label}', { handle: holder.handle, label: ticket.label }),
  waited: ({ holder, ticket }, me) => (holder.handle === me
    ? tr('your claim for {label} already waits for it', { label: ticket.label })
    : tr('the claim of {handle} for {label} already waits for it', { handle: holder.handle, label: ticket.label })),
  handed_over: ({ holder }) => tr('{handle} holds it for clean-up; your claim waits until they hand it over', { handle: holder.handle }),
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
      onInput: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLInputElement) {
          onTick(currentTarget.checked);
        }
      },
    }),
    h('span', { class: 'mono' }, area),
    taken === null ? null : h('span', { class: 'faint' }, SAYS[taken.way](taken, me)),
    fixed && taken === null ? h('span', { class: 'faint' }, tr('the item names it, so agents take it')) : null,
  );
}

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
  /** @param {{ who: import('./kanban-start-choice.js').Who, title: string, note: string, disabled: boolean }} props */
  const mode = ({ who, title, note, disabled }) => h(
    'label',
    { class: 'choice', key: who },
    h('input', {
      type: 'radio',
      name: 'who',
      value: who,
      checked: chosen.who === who,
      disabled,
      onInput: () => choose({ ...chosen, who }),
    }),
    h('span', {}, h('b', {}, title), h('small', {}, note)),
  );
  return h(
    'fieldset',
    { ref: box, class: 'choices', ...(obstacle === null ? {} : { 'aria-describedby': OBSTACLE_ID }) },
    h('legend', {}, tr('Who works on it')),
    mode({
      who: 'agents',
      title: tr('My agents'),
      note: tr('A run on your machine claims the item, does the work and opens a pull request for what it changed.'),
      disabled: obstacle !== null && chosen.who !== 'agents',
    }),
    obstacle === null
      ? null
      : h('p', { class: 'hint', id: OBSTACLE_ID, 'aria-busy': known ? undefined : 'true' }, obstacle.words, h(ToRun, { remedy: obstacle.remedy })),
    mode({
      who: 'me',
      title: tr('I do'),
      note: tr('You hold the item and its areas until you release it or its pull request merges.'),
      disabled: false,
    }),
  );
}

/**
 * What a start like an earlier one cannot have of it. Its place stays, so that what comes later is announced.
 * @param {{ gone: readonly string[] }} props
 */
const Gone = ({ gone }) => h('div', { class: 'gone', role: 'status' }, gone.map((words) => h('p', { class: 'hint', key: words }, words)));

/** The id of the heading over what the item says. */
const BRIEF_ID = 'kb-brief';

/**
 * What the item says to do, which the agents work by, and the name of what was read for the request.
 * @param {{ brief: import('./kanban-brief.js').Brief }} props
 */
const WhatItSays = ({ brief: { item } }) => (item === null ? null : h(
  'section',
  { class: 'brief', 'aria-labelledby': BRIEF_ID },
  h('h3', { id: BRIEF_ID }, tr('What your agents will work by')),
  item.summary === null
    ? h('p', { class: 'hint' }, item.files.length === 0
      ? tr('Nobody described it yet, so they have its title only.')
      : tr('Nobody described it yet, so they have its title and its files only.'))
    : h('div', { class: 'brief__text', tabIndex: 0 }, h(Formatted, { text: item.summary, open: null })),
  item.files.length === 0
    ? null
    : h('p', { class: 'brief__files' }, trCount('They read its file too:', 'They read its {count} files too:', item.files.length), ' ', item.files.map(({ id, name }, at) => [at === 0 ? '' : ', ', h('span', { class: 'brief__file', key: id }, name)])),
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
export function useClaim({ kanban, board, card, item, pick, control, looked, brief, starts, refused }) {
  const { me, taken, choices } = board;
  const [picked, choose] = useState(/** @type {Chosen} */ (UNCHOSEN));
  const [added, setAdded] = useState(/** @type {readonly string[]} */ ([]));
  const [unticked, setUnticked] = useState(/** @type {readonly string[]} */ ([]));
  const beginning = useBeginning({ kanban, pick, item, control });
  const { earlier, note } = beginning;
  const says = brief.item;
  const ground = {
    control: looked ? control : NOT_KNOWN,
    brief,
    card,
    board,
    added: added.filter((area) => !unticked.includes(area)),
    goesOnIn: beginning.goesOnIn(starts, picked.machine),
  };
  const offer = startOffer(ground);
  const chosen = settleLike(picked, offer, earlier);
  useLayoutEffect(() => choose(chosen), [chosen.who, chosen.machine?.listener]);

  const agents = chosen.who === 'agents';
  const on = offer.machines.find(({ machine, fits }) => fits && machine.listener === chosen.machine?.listener)?.machine ?? null;
  const from = useStartFrom(beginning, { kanban, on: agents ? on : null, starts, refused, cards: board.cards });
  const stops = startStops(chosen, offer, brief.status) ?? (chosen.who === 'me' ? heldAlready(card) : null) ?? from.stops;
  const given = agents ? says : null;
  const likely = (given ?? card)?.areas.map((area) => area.full) ?? [];
  const listed = [...likely, ...added.filter((area) => !likely.includes(area))];
  const others = choices.areas.filter((area) => !listed.includes(area));
  const fields = [
    h(WhoWorks, { offer, chosen, choose }),
    earlier === null && note === null
      ? null
      : h(Gone, { gone: agents ? [...(note === null ? [] : [note]), ...goneFrom(earlier, offer, on), ...from.gone] : [] }),
    // What every one of them lacks is told before its person chooses agents: with it no run is suggested.
    offer.machines.length > 0 && (agents || offer.machines.every(({ fits, remedy }) => !fits || remedy !== null))
      ? h(Machines, {
        machines: offer.machines,
        chosen,
        choose: (next) => {
          beginning.turnTo(next.machine, chosen.machine);
          choose(next);
        },
      })
      : null,
    agents && on !== null ? h(WhichAgents, { key: on.listener, pairs: on.agents, chosen, choose }) : null,
    agents && on !== null ? h(WhichPipeline, { key: `pipeline ${on.listener}`, machine: on, chosen, choose }) : null,
    from.fields,
    agents ? h(WhatItSays, { brief }) : null,
    h(
      'fieldset',
      { class: 'choices' },
      h('legend', {}, tr('Areas nobody else may edit meanwhile')),
      listed.map((area) => h(AreaChoice, {
        key: area,
        area,
        me,
        taken: taken.find((one) => one.area === area && !(agents && takesOver(ground, one))) ?? null,
        fixed: agents && likely.includes(area),
        ticked: !unticked.includes(area),
        onTick: (ticked) => setUnticked(ticked ? unticked.filter((one) => one !== area) : [...unticked, area]),
      })),
      others.length === 0 ? null : h(
        'select',
        {
          class: 'input',
          'aria-label': tr('Add an area'),
          onChange: (/** @type {Event} */ { currentTarget }) => {
            if (currentTarget instanceof HTMLSelectElement && currentTarget.value !== '') {
              setAdded([...added, currentTarget.value]);
              currentTarget.value = '';
            }
          },
        },
        h('option', { value: '' }, tr('Add an area…')),
        others.map((area) => h('option', { key: area, value: area }, area)),
      ),
    ),
    h(
      'p',
      { class: 'hint' },
      tr('When nothing is heard of the work for long, the claim goes silent and others can take it over.'),
      choices.tracker !== null && card !== null && !isReferenced(card.ticket)
        ? ` ${tr('An issue with its title and description opens in the tracker.')}`
        : null,
    ),
    h(Stops, { why: stops }),
  ];
  return { fields, stops, says: from.says, ...(given === null ? {} : { title: plain(given.title) }) };
}
