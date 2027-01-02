// @ts-check
/** A pull request that a machine tells of, as one of a list to choose from. */

import { withSignsShown } from './hidden-signs.js';
import { shortNameOf } from './kanban-pull-names.js';
import { Theirs } from './kanban-start-parts.js';
import { h } from './preact.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./kanban-starts.js').OfferedPull} OfferedPull */

/** @param {{ pull: OfferedPull }} props */
export const PullTitle = ({ pull: { pr, title } }) => h('b', {}, `${shortNameOf(pr)} `, h(Theirs, { text: title }));

/** What is told of a pull request beside its title. @param {{ pull: OfferedPull, whyNot: string | null }} props `whyNot` is why it cannot be chosen */
export const PullFacts = ({ pull: { author, base, branch, isDraft, isFork }, whyNot }) => [
  h('small', {}, author === null ? null : [trWith('by {author}', { author: h(Theirs, { text: author }) }), ' · '], trWith('into {branch}', { branch: h(Theirs, { text: base }) }), ' · ', trWith('from {branch}', { branch: h(Theirs, { text: branch }) })),
  isDraft || isFork
    ? h('small', { class: 'choice__tags' }, isDraft ? h('span', { class: 'tag' }, tr('Draft')) : null, isDraft && isFork ? ' ' : null, isFork ? h('span', { class: 'tag tag--warn' }, tr('From a fork')) : null)
    : null,
  whyNot === null ? null : h('small', {}, withSignsShown(whyNot)),
];
