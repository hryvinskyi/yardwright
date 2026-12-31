// @ts-check
/** What a machine found when it looked itself over: first what stops its runs and how that is put right. */

import { isFocusLost } from './focus-lost.js';
import { ToRun } from './kanban-claim-agents.js';
import { LISTEN_FOR_COMMANDS } from './kanban-control.js';
import { DOES } from './machine-roles.js';
import { NotOpen, obstaclesOf } from './machine-sealed-view.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./machine-check.js').CheckedPart} CheckedPart */
/** @typedef {import('./machine-check.js').PartStanding} PartStanding */
/** @typedef {import('./machine-check-desk.js').Card} Card */
/** @typedef {import('./machine-form-view.js').Obstacle} Obstacle */

/** The command that says the same in a terminal of the machine. */
const DOCTOR = 'yw doctor';

/** The command that says there why no run can start. */
const PREFLIGHT = 'yw run preflight';

/** How a machine is looked over that is not asked for it from here. @type {Obstacle} */
export const IN_TERMINAL = Object.freeze({
  words: tr('Whether it has all that a run needs is said in its terminal.'),
  remedy: { words: tr('Run in its checkout:'), command: DOCTOR },
});

/** Why nothing was found. */
const OBSTACLES = Object.freeze({
  ...obstaclesOf({ what: tr('findings'), file: '', own: {} }).now,
  commands: {
    words: tr('The machine takes no code from here now.'),
    remedy: { words: tr('To look from here, have it listen again with:'), command: LISTEN_FOR_COMMANDS },
  },
  insecure: {
    words: tr('This browser cannot open what the machine seals on a page without HTTPS. Open yw at an address that begins with https://.'),
    remedy: { words: tr('Or run in its checkout:'), command: DOCTOR },
  },
});

/** What the parts are called that say no more of themselves. @type {Readonly<Record<import('./machine-check.js').PlainPart, string>>} */
const NAMED = Object.freeze({
  sign_in: tr('Sign-in to this server'),
  hooks: tr('The hooks of yw'),
  settings: tr('The settings of its runs'),
  forge_sign_in: tr('Sign-in of gh'),
  agents_at_work: tr('Whether the agents are signed in and the hooks of yw reach them'),
  pool: tr('Where its runs work'),
});

/** @param {CheckedPart} part */
function nameOf(part) {
  switch (part.part) {
    case 'program':
      return part.name;
    case 'agent':
      return [`${DOES[part.role]}: ${part.program ?? tr('no agent')}`, ...(part.profile === null ? [] : [part.profile])].join(' · ');
    case 'checks':
      return trCount('Whether 1 check passes', 'Whether {count} checks pass', part.count);
    case 'installed':
      return part.what;
    default:
      return NAMED[part.part];
  }
}

/** What a person does about a part that is not as it should be and gives no reason of its own. @type {Readonly<Partial<Record<CheckedPart['part'], Obstacle>>>} */
const ADVICE = Object.freeze({
  sign_in: { words: tr('yw is not signed in there.'), remedy: { words: tr('Sign it in there:'), command: 'yw login' } },
  hooks: { words: tr('YW_OFF is set there, which switches them off for the agents you start yourself. Those of its runs keep them.'), remedy: null },
  program: { words: tr('It is not installed there.'), remedy: null },
  agent: { words: tr('The machine did not say why. Close this to read it on the card of the machine.'), remedy: null },
  forge_sign_in: { words: tr('gh is not signed in there.'), remedy: { words: tr('Sign it in there:'), command: 'gh auth login' } },
});

/** What they do about any other that stops a run: a machine leaves its reasons out when they are too long to be sealed. @type {Obstacle} */
const UNTOLD = Object.freeze({ words: tr('The machine did not say why.'), remedy: { words: tr('Read it there:'), command: PREFLIGHT } });

/** What to do about a part that says nothing itself; `null` where there is nothing to do. @param {CheckedPart} part @returns {Obstacle | null} */
function adviceOn({ part, standing, why }) {
  if (why !== null || standing === 'unseen') {
    return null;
  }
  return ADVICE[part] ?? (standing === 'amiss' ? UNTOLD : null);
}

/**
 * Which runs an agent that cannot work stops; `null` when that is every one.
 * @param {Extract<CheckedPart, { part: 'agent' }>} part
 * @param {boolean} hasProfiles whether the machine has profiles, each with agents of its own
 */
function stoppedByAgent({ role, profile }, hasProfiles) {
  if (role === 'reviewer') {
    if (profile !== null) {
      return tr('This stops only the runs that have a review and are started with the profile {profile}.', { profile });
    }
    return hasProfiles ? tr('This stops only the runs that have a review and name no profile.') : tr('This stops only the runs that have a review.');
  }
  if (profile !== null) {
    return tr('This stops only the runs that are started with the profile {profile}.', { profile });
  }
  return hasProfiles ? tr('This stops only the runs that name no profile.') : null;
}

/** The program that opens pull requests. */
const FORGE = 'gh';

/** Which runs a part stops that is not as they need it; `null` when that is every one. @param {CheckedPart} part @param {boolean} hasProfiles */
function stoppedBy(part, hasProfiles) {
  if (part.part === 'agent') {
    return stoppedByAgent(part, hasProfiles);
  }
  return part.part === 'forge_sign_in' || (part.part === 'program' && part.name === FORGE)
    ? tr('This stops only the runs that open a pull request.')
    : null;
}

/** Why a part is not as it should be, and which runs that stops where it is not all of them. @param {{ part: CheckedPart, hasProfiles: boolean }} props */
const Why = ({ part, hasProfiles }) => {
  const advice = adviceOn(part);
  const stops = part.standing === 'amiss' ? stoppedBy(part, hasProfiles) : null;
  return [
    part.why === null ? null : h('p', { key: 'why', class: 'checked__why' }, part.why),
    advice === null ? null : h('p', { key: 'advice' }, advice.words, h(ToRun, { remedy: advice.remedy })),
    stops === null ? null : h('p', { key: 'stops' }, stops),
  ];
};

/** The parts by how they stand, in the order they are read. @type {readonly { standing: PartStanding, title: string }[]} */
const GROUPS = Object.freeze([
  { standing: 'amiss', title: tr('This stops its runs') },
  { standing: 'unseen', title: tr('Only a run shows this') },
  { standing: 'fit', title: tr('This is in order') },
  { standing: 'absent', title: tr('Not there, and a run can do without it') },
]);

/** @param {readonly CheckedPart[]} parts */
const summaryOf = (parts) => {
  const amiss = parts.filter(({ standing }) => standing === 'amiss').length;
  return amiss === 0 ? tr('Nothing that was found stops a run there.') : trCount('1 thing stops its runs.', '{count} things stop its runs.', amiss);
};

/** @param {{ parts: readonly CheckedPart[], again: () => void, close: () => void }} props */
function Found({ parts, again, close }) {
  const summary = useRef(/** @type {HTMLParagraphElement | null} */ (null));
  // The button that asked is gone with what it stood in.
  useLayoutEffect(() => {
    if (isFocusLost()) {
      summary.current?.focus();
    }
  }, []);
  const hasProfiles = parts.some((part) => part.part === 'agent' && part.profile !== null);
  return h(
    'div',
    { class: 'setup checked' },
    h('p', { class: 'checked__sum', role: 'status', tabIndex: -1, ref: summary }, summaryOf(parts)),
    GROUPS.map(({ standing, title }) => ({ standing, title, of: parts.filter((part) => part.standing === standing) })).filter(({ of }) => of.length > 0).map(({ standing, title, of }) => h(
      'div',
      { key: standing, class: 'setup__group' },
      h('h4', {}, title),
      h('ul', { class: `checked__parts checked__parts--${standing}` }, of.map((part) => h(
        'li',
        { key: nameOf(part) },
        h('span', { class: part.part === 'program' ? 'mono' : undefined }, nameOf(part)),
        standing === 'fit' ? null : h(Why, { part, hasProfiles }),
      ))),
    )),
    h(
      'div',
      { class: 'acts' },
      h('button', { type: 'button', class: 'btn btn--small', onClick: again }, tr('Check again')),
      h('button', { type: 'button', class: 'btn btn--small', onClick: close }, tr('Close')),
    ),
  );
}

/** @param {{ id: string, listener: string, card: Card, desk: import('./machine-check-desk.js').CheckDesk }} props */
export const MachineCheck = ({ id, listener, card, desk }) => (card.kind === 'found'
  ? h(Found, {
    parts: card.parts,
    again: () => {
      desk.again(listener).catch((error) => console.error('yw: a machine could not be asked to look itself over', error));
    },
    close: () => desk.close(listener),
  })
  : h(NotOpen, {
    id,
    listener,
    desk,
    card,
    obstacle: card.kind === 'reading' ? null : OBSTACLES[card.why],
    waits: tr('The machine looks itself over…'),
  }));
