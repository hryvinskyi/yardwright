// @ts-check
/** The button with which an approved candidate is published, what stands at it, and the question before the press counts. */

import { AskFirst } from './ask-first.js';
import { shortOf } from './candidate-report-view.js';
import { listed } from './candidate-facts.js';
import { SendButton } from './connection-view.js';
import { ChoiceRows } from './kanban-choice-rows.js';
import { h, useState } from './preact.js';
import { tr, trOf } from './translate.js';

/** @typedef {import('./candidate-publishing.js').Publishable} Publishable */
/** @typedef {import('./candidate-publishing.js').Publishing} Publishing */
/** @typedef {import('./candidate-publishing.js').Said} Said */

/** How many changes the question names. */
const MOST_NAMED = 20;

/** @type {Readonly<Record<Said['tone'], string>>} */
const LOOKS = Object.freeze({ plain: 'candidate-publish__plain', busy: 'candidate-publish__plain', warn: 'callout', bad: 'callout callout--bad' });

/** What the button is called. @param {boolean} goesOn */
const pressed = (goesOn) => (goesOn ? tr('Go on') : tr('Publish it'));

/** @param {{ publishing: Publishing, press: () => void }} props */
export const PublishHere = ({ publishing: { says, offers, goesOn }, press }) => [
  // It takes the focus of the button while that is gone.
  h('div', { key: 'says', class: 'candidate-publish__says', role: 'status', tabIndex: -1 }, says.map(({ place, tone, lead, words }) => h(
    'div',
    { key: `${place} ${lead}`, class: LOOKS[tone] },
    h('p', {}, lead),
    words === null ? null : h('p', { class: 'candidate__words' }, words),
  ))),
  offers.length === 0 ? null : h(SendButton, { key: 'publish', type: 'button', class: 'btn btn--pri', onClick: press }, pressed(goesOn)),
];

/**
 * The question before a publication begins.
 * @param {{ publishable: Publishable, publishing: Publishing, agree: (place: string) => void, leave: () => void }} props
 */
export function PublishFirst({ publishable: { name, recipient, changes, commit }, publishing: { offers, goesOn }, agree, leave }) {
  const [chosen, choose] = useState(/** @type {string | null} */ (null));
  const from = offers.find(({ id }) => id === chosen) ?? offers[0];
  return h(AskFirst, {
    title: tr('Publish {name} to {recipient}?', { name, recipient }),
    send: pressed(goesOn),
    making: { busy: false, why: '' },
    submit: () => {
      if (from !== undefined) {
        agree(from.id);
      }
    },
    close: leave,
    children: [
      h(
        'dl',
        { key: 'what', class: 'kv candidate-publish__what' },
        h('dt', {}, trOf('a candidate', 'Changes')),
        h('dd', {}, listed({ first: changes.slice(0, MOST_NAMED), more: Math.max(0, changes.length - MOST_NAMED) })),
        h('dt', {}, tr('Joined commit')),
        h('dd', {}, h('span', { class: 'mono', title: commit }, shortOf(commit))),
        offers.length > 1 || from === undefined ? null : [h('dt', { key: 'from' }, tr('Machine')), h('dd', { key: 'place' }, from.label)],
      ),
      offers.length < 2 ? null : h(ChoiceRows, {
        key: 'from',
        legend: tr('From which machine'),
        name: 'from',
        rows: offers.map(({ id, label }) => ({ value: id, title: label, says: [], out: false, on: id === from?.id, choose: () => choose(id) })),
      }),
      goesOn ? h('p', { key: 'before' }, tr('The program that publishes is first asked what came of the attempt before.')) : null,
      h('p', { key: 'ends' }, tr('It cannot be stopped from here once it began.')),
    ],
  });
}
