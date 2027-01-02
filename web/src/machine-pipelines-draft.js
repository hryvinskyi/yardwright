// @ts-check
/** What the machine says of a draft: whether a run can follow it, and how it differs from the file there; and the versions it kept. */

import { clockText } from './clock-text.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./machine-pipelines.js').Place} Place */

const SIGNS = Object.freeze({ kept: ' ', removed: '−', added: '+' });
const SPOKEN = Object.freeze({ kept: '', removed: tr('Removed:'), added: tr('Added:') });

/** The lines of a place with their numbers: a removed one has that of the file, and any other that of the draft. @param {Place} place */
function numbered({ from, to, lines }) {
  let [old, now] = [from, to];
  return lines.map((line) => {
    const number = line.fate === 'removed' ? old : now;
    old += line.fate === 'added' ? 0 : 1;
    now += line.fate === 'removed' ? 0 : 1;
    return { ...line, number };
  });
}

/** How the draft differs from the file. @param {{ changes: readonly Place[] }} props */
export const Changes = ({ changes }) => h(
  'section',
  { class: 'setup__group' },
  h('h4', {}, tr('What saving changes in the file')),
  changes.length === 0 ? h('p', { class: 'hint' }, tr('Nothing: the file says the same.')) : h(
    'div',
    { class: 'diff diff--wrap pipe__diff', role: 'group', tabIndex: 0, 'aria-label': tr('What saving changes in the file') },
    changes.map((place) => [
      h('p', { key: `${place.from} ${place.to}`, class: 'hunk' }, tr('From line {line}', { line: String(place.to) })),
      numbered(place).map(({ fate, text, number }, at) => h(
        'div',
        { key: `${place.from} ${place.to} ${at}`, class: `dl dl--${fate}` },
        h('span', { class: 'ln', 'aria-hidden': 'true' }, String(number)),
        h('code', {}, h('span', { class: 'sign', 'aria-hidden': 'true' }, SIGNS[fate]), SPOKEN[fate] === '' ? null : h('span', { class: 'visually-hidden' }, `${SPOKEN[fate]} `), text),
      )),
    ]),
  ),
);

/**
 * The versions of a description, the newest first, each of which can take the place of the draft.
 * @param {{ versions: readonly import('./machine-pipelines.js').Version[], taking: number | string | null, take: (version: number) => void }} props
 */
export const Versions = ({ versions, taking, take }) => (versions.length === 0 ? null : h(
  'details',
  { class: 'setup__profile pipe__fold' },
  h('summary', {}, h('span', { class: 'setup__line' }, h('b', {}, tr('Versions')), h('span', {}, String(versions.length)))),
  h(
    'div',
    { class: 'setup__inside' },
    h('p', { class: 'hint' }, tr('A version is kept when a run begins with the pipeline and when it is saved here. Taking one puts its text in place of what you have, and changes nothing until you save.')),
    h('ul', { class: 'pipe__versions' }, [...versions].sort((one, other) => other.number - one.number).map(({ number, since }) => h(
      'li',
      { key: number },
      h('b', {}, tr('Version {number}', { number: String(number) })),
      h('time', { dateTime: since.toISOString(), class: 'dim' }, clockText(since, new Date())),
      h('button', { type: 'button', class: 'btn btn--small', disabled: taking !== null, 'aria-label': tr('Take version {number}', { number: String(number) }), onClick: () => take(number) }, taking === number ? tr('Taking…') : tr('Take')),
    ))),
  ),
));
