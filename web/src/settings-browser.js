// @ts-check
/** The part of the settings that says what this browser keeps for yw, and has it forgotten. */

import { h, useState } from './preact.js';
import { Opened } from './settings-opened.js';
import { Part } from './settings-part.js';
import { tr } from './translate.js';

/** @typedef {Pick<import('./kept-all.js').BrowserKept, 'hasUnsent' | 'forget'>} Kept */

/** What goes, before it does. @param {{ kept: Kept, onForgotten: () => void, onCancel: () => void }} props */
const Question = ({ kept, onForgotten, onCancel }) => [
  h('p', { key: 'goes' }, tr('This is forgotten, for everybody who signed in here:')),
  h(
    'ul',
    { key: 'list', class: 'settings__goes' },
    h('li', {}, tr('the colours, the language, the left panel, the key that sends, the editor and where your machines are')),
    h('li', {}, tr('what you hid on the board, and the hints you closed')),
    h('li', {}, tr('the alerts of this tab and their sound')),
    kept.hasUnsent() ? h('li', {}, h('b', {}, tr('what was typed in this tab and not sent. Nobody can bring it back.'))) : null,
  ),
  h('p', { key: 'stays', class: 'hint' }, tr('You stay signed in, and what the server has stays there. Other open tabs keep their alerts and what was typed in them until you close them.')),
  h(
    'div',
    { key: 'acts', class: 'acts' },
    h('button', { type: 'button', class: 'btn btn--bad', onClick: onForgotten }, tr('Forget it')),
    h('button', { type: 'button', class: 'btn', onClick: onCancel }, tr('Cancel')),
  ),
];

/** @param {{ kept: Kept }} props */
export function Browser({ kept }) {
  const [isForgotten, setForgotten] = useState(false);
  return h(
    Part,
    { id: 'settings-browser', title: tr('What this browser keeps'), says: tr('Your choices above and what you typed and did not send are kept by this browser, not by the server.') },
    h(Opened, {
      button: tr('Forget it…'),
      name: tr('Forget what this browser keeps?'),
      onOpen: () => setForgotten(false),
      shown: (close) => h(Question, {
        kept,
        onForgotten: () => {
          kept.forget();
          setForgotten(true);
          close();
        },
        onCancel: close,
      }),
    }),
    h('p', { class: 'hint', role: 'status' }, isForgotten ? tr('Forgotten. You are still signed in.') : ''),
  );
}
