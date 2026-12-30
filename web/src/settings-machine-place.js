// @ts-check
/** Where a machine stands as seen from this browser, on its card in the settings, and the form that changes it. */

import { editorsOver } from './editors.js';
import { Field } from './kanban-form-parts.js';
import { h, useState } from './preact.js';
import { NotKept, oneOf } from './settings-choices.js';
import { Opened } from './settings-opened.js';
import { readSshName, sshText } from './ssh-name.js';
import { tr, trList, trWith } from './translate.js';

/** @typedef {Pick<import('./machine-places.js').MachinePlaces, 'at' | 'put'>} Places */
/** @typedef {import('./ssh-name.js').SshName} SshName */
/** @typedef {'here' | 'over'} Place */

/** @type {readonly { value: Place, label: string, says?: string }[]} */
const PLACES = Object.freeze([
  { value: 'here', label: tr('On this computer') },
  { value: 'over', label: tr('On another computer, over SSH'), says: tr('An editor that can is led there. For another one an item gives you the command and the path.') },
]);

const REFUSED = tr('Write a host, like build.example.com, with a user before @ and a port after : where they are needed. A computer with an IPv6 address needs a name in ~/.ssh/config.');

/** Which editors open files there. @param {SshName} at */
function ledThere(at) {
  const names = trList(editorsOver(at));
  return at.port === null
    ? tr('Files open there in {names}.', { names })
    : tr('With a port, files open there only in {names}. For the other editors give the computer a name in ~/.ssh/config, and write that name here.', { names });
}

/** @param {{ id: string, host: string, at: SshName | null, put: (at: SshName | null) => boolean, close: () => void }} props */
function PlaceForm({ id, host, at, put, close }) {
  const [place, setPlace] = useState(/** @type {Place} */ (at === null ? 'here' : 'over'));
  const [name, setName] = useState(at === null ? '' : sshText(at));
  const [refused, setRefused] = useState(/** @type {'name' | 'unkept' | null} */ (null));
  const isWrong = refused === 'name' && place === 'over';
  const typed = readSshName(name.trim());
  const onSubmit = (/** @type {SubmitEvent} */ event) => {
    event.preventDefault();
    if (place === 'over' && typed === null) {
      setRefused('name');
      document.getElementById(id)?.focus();
    } else if (put(place === 'over' ? typed : null)) {
      close();
    } else {
      setRefused('unkept');
    }
  };
  return h(
    'form',
    { class: 'settings__form', 'aria-label': tr('Where {host} is', { host }), noValidate: true, onSubmit },
    oneOf({ legend: tr('Where are the files of {host}?', { host }), name: `${id}-is`, value: place, options: PLACES, pick: setPlace }),
    place === 'here' ? null : h(Field, {
      id,
      label: tr('Its name for SSH'),
      hint: [tr('What you type after ssh, like alice@build.example.com or alice@build.example.com:2222.'), ...(typed === null ? [] : [ledThere(typed)])].join(' '),
      children: [
        h('input', {
          key: 'input',
          class: 'input mono',
          id,
          autocomplete: 'off',
          autocapitalize: 'none',
          spellcheck: false,
          value: name,
          'aria-invalid': isWrong,
          'aria-describedby': isWrong ? `${id}-why ${id}-hint` : `${id}-hint`,
          onInput: (/** @type {Event} */ { currentTarget }) => {
            if (currentTarget instanceof HTMLInputElement) {
              setName(currentTarget.value);
            }
          },
        }),
        isWrong ? h('p', { key: 'why', class: 'field-error', id: `${id}-why`, role: 'alert' }, REFUSED) : null,
      ],
    }),
    refused === 'unkept' ? h(NotKept, {}) : null,
    h(
      'div',
      { class: 'acts' },
      h('button', { type: 'submit', class: 'btn btn--small btn--pri' }, tr('Save')),
      h('button', { type: 'button', class: 'btn btn--small', onClick: close }, tr('Cancel')),
    ),
  );
}

/** @param {{ machine: import('./kanban-control.js').Machine, places: Places }} props */
export function MachinePlace({ machine: { id, listener, host, repository }, places }) {
  const at = places.at(id);
  return h(
    'div',
    { class: 'settings__place' },
    h('p', { class: 'dim' }, at === null ? tr('Its files are on this computer.') : trWith('Its files are on another computer: {name}.', { name: h('span', { class: 'mono' }, sshText(at)) })),
    h(Opened, {
      button: tr('Where it is…'),
      name: tr('Where {host} is', { host }),
      label: tr('Where it is… {host} · {repository}', { host, repository }),
      isSmall: true,
      shown: (close) => h(PlaceForm, { id: `place-${listener}`, host, at, put: (to) => places.put(id, to), close }),
    }),
  );
}
