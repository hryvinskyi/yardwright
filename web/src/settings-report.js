// @ts-check
/** The part of the settings that leads to where a problem with yw is reported, with what the report says. */

import { h } from './preact.js';
import { Opened } from './settings-opened.js';
import { Part } from './settings-part.js';

/** @typedef {import('./problem-report.js').ProblemReport} ProblemReport */

const PRIVATELY = 'https://github.com/hryvinskyi/yardwright#security';

/** @param {string} href */
const outside = (href) => ({ href, target: '_blank', rel: 'noopener noreferrer' });

/** @type {Readonly<Record<ProblemReport['taker'], { says: string, leads: string, warns: () => import('./preact.js').ComponentChildren }>>} */
const TAKERS = Object.freeze({
  makers: {
    says: 'Your report is a new issue on GitHub, and everybody can read it. It begins with this text, and you say the rest there:',
    leads: 'Go on to GitHub',
    warns: () => [
      'Name nothing there that is not public: no people, no code, no address. A hole in the security of yw is not for an issue: ',
      h('a', { class: 'lnk lnk--named', ...outside(PRIVATELY) }, 'how to report it privately'),
      '.',
    ],
  },
  operator: {
    says: 'Whoever runs this server takes your report. Copy this text, and say the rest there:',
    leads: 'Go on to where reports are taken',
    warns: () => null,
  },
});

/** @param {{ report: ProblemReport, close: () => void }} props */
function Report({ report: { text, taker, address }, close }) {
  const { says, leads, warns } = TAKERS[taker];
  return [
    h('p', { key: 'says' }, says),
    h('pre', { key: 'text', class: 'settings__text', tabIndex: 0, 'aria-label': 'What the report says' }, text),
    h('p', { key: 'warns', class: 'hint' }, warns()),
    h(
      'div',
      { key: 'acts', class: 'acts' },
      h('a', { class: 'btn btn--pri', ...outside(address) }, leads),
      h('button', { type: 'button', class: 'btn', 'data-copy': text }, 'Copy the text'),
      h('button', { type: 'button', class: 'btn', onClick: close }, 'Close'),
    ),
  ];
}

/** @param {{ report: ProblemReport }} props */
export const Problems = ({ report }) => h(
  Part,
  { id: 'settings-report', title: 'Report a problem', says: 'When yw itself does something wrong.' },
  h(Opened, {
    button: 'Report a problem with Yardwright…',
    name: 'Report a problem with Yardwright',
    shown: (close) => h(Report, { report, close }),
  }),
);
