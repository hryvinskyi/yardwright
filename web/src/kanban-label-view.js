// @ts-check
/** How a label is drawn, wherever it stands, and how those of a card are. */

import { onCard } from './kanban-labels.js';
import { Hidden } from './kanban-parts.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** A label: its name, with a dot of its colour. @param {{ label: import('./kanban-labels.js').Label }} props */
export const Label = ({ label: { name, colour } }) => h('span', { class: `lbl lc-${colour}`, title: name }, name);

/**
 * The labels of a card: the first few by name, and how many more there are.
 * @param {{ labels: readonly import('./kanban-labels.js').Label[], id?: string }} props
 */
export function CardLabels({ labels, id }) {
  const { shown, others } = onCard(labels);
  return shown.length === 0 ? null : h(
    'span',
    { class: 'labels', id },
    h(Hidden, { children: `${tr('Labels')}: ` }),
    shown.map((label) => h(Label, { key: label.name, label })),
    others.length === 0 ? null : h(
      'span',
      { class: 'labels__more', title: others.join('\n') },
      h('span', { 'aria-hidden': 'true' }, `+${others.length}`),
      h(Hidden, { children: ` ${tr('and {names}', { names: others.join(', ') })}` }),
    ),
  );
}
