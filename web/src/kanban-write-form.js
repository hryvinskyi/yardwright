// @ts-check
/** The form of a message to whoever holds an item: it goes to the one who held it when the form was opened. */

import { filledWith } from './kanban-filled.js';
import { Field } from './kanban-form-parts.js';
import { h, useState } from './preact.js';
import { tr } from './translate.js';

/** The most characters of a subject. */
const SUBJECT_MAX = 200;

/** @param {import('./kanban-dialog.js').BodyProps} props */
export function WriteTo({ card, pick, draft }) {
  const [kept] = useState(() => filledWith(draft));
  const [subject] = useState(() => (card === null ? '' : `${card.ticket.label} ${card.title}`));
  return [
    h('input', { type: 'hidden', name: 'to', value: pick }),
    h('input', { type: 'hidden', name: 'subject', value: Array.from(subject || tr('About an item')).slice(0, SUBJECT_MAX).join('') }),
    h(Field, {
      id: 'kb-message',
      label: tr('Message'),
      hint: tr('It starts a conversation about this item. The answer comes to your Inbox.'),
      children: h('textarea', {
        class: 'textarea',
        id: 'kb-message',
        name: 'body',
        rows: 4,
        required: true,
        'data-sends': true,
        defaultValue: kept.text('body'),
        'aria-describedby': 'kb-message-hint',
      }),
    }),
  ];
}
