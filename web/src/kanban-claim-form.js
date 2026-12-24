// @ts-check
/**
 * The form of a claim: the areas nobody else may edit meanwhile, and what claiming the item brings
 * with it.
 */

import { isReferenced } from './kanban-references.js';
import { h, useState } from './preact.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-cards.js').TakenArea} TakenArea */

/**
 * How a command names an item: by its reference, or by its id when it has none.
 * @param {Card} card
 * @returns {string}
 */
const keyOf = ({ id, ticket }) => (isReferenced(ticket) ? ticket.title : String(id));

/**
 * What is said of an area the claim does not simply get.
 * @type {Readonly<Record<import('./kanban-cards.js').Way, (taken: TakenArea, me: string) => string>>}
 */
const SAYS = Object.freeze({
  held: ({ holder, ticket }) => `held by ${holder.handle} for ${ticket.label}`,
  waited: ({ holder, ticket }, me) =>
    `${holder.handle === me ? 'your claim' : `the claim of ${holder.handle}`} for ${ticket.label} already waits for it`,
  handed_over: ({ holder }) => `${holder.handle} holds it for clean-up; your claim waits until they hand it over`,
});

/**
 * An area to tick. One another member holds is out of reach, unless they hold it for clean-up: then
 * the claim waits until they hand it over, unless another waits for it already.
 * @param {{ area: string, taken: TakenArea | null, me: string }} props
 */
function AreaChoice({ area, taken, me }) {
  const blocked = taken !== null && taken.way !== 'handed_over';
  return h(
    'label',
    { class: 'check' },
    h('input', { type: 'checkbox', name: 'area', value: area, defaultChecked: !blocked, disabled: blocked }),
    h('span', { class: 'mono' }, area),
    taken === null ? null : h('span', { class: 'faint' }, SAYS[taken.way](taken, me)),
  );
}

/** @param {import('./kanban-dialog.js').BodyProps} props */
export function ClaimItem({ board: { me, taken, choices }, card }) {
  const likely = card?.areas.map((area) => area.full) ?? [];
  const [added, setAdded] = useState(/** @type {readonly string[]} */ ([]));
  const listed = [...likely, ...added];
  const others = choices.areas.filter((area) => !listed.includes(area));
  return [
    h(
      'p',
      { class: 'dim' },
      'You hold the item and its areas until you release it or its pull request merges. When nothing is heard of the work for long, the claim goes silent and others can take it over.',
    ),
    choices.tracker !== null && card !== null && !isReferenced(card.ticket)
      ? h('p', { class: 'dim' }, 'An issue with its title and description opens in the tracker.')
      : null,
    h(
      'fieldset',
      { class: 'choices' },
      h('legend', {}, 'Areas nobody else may edit meanwhile'),
      listed.map((area) => h(AreaChoice, { key: area, area, me, taken: taken.find((one) => one.area === area) ?? null })),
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
    card === null
      ? null
      : h('p', { class: 'hint' }, 'To let your agents do it, run in its checkout: ', h('span', { class: 'mono' }, `yw run ${keyOf(card)}`)),
  ];
}
