// @ts-check
/**
 * The page of the settings: who the person is for the project, how the pages look, which key sends what
 * is typed, which editor files are opened in, what calls the person, the texts the person saved, the labels
 * of the project, and what the person's machines are set to. Each choice acts at once; only a text and a
 * label are saved. The machines only tell what
 * they are set to: their settings are files of their own.
 *
 * What the server is asked for stands last: it grows when the answer comes, and so moves nothing that a
 * link from another page led to.
 */

import { accountRows, newToken } from './account.js';
import { EDITORS } from './editors.js';
import { ToRun } from './kanban-claim-agents.js';
import { LISTEN } from './kanban-control.js';
import { pairWords } from './kanban-pairs.js';
import { lackOf } from './kanban-start.js';
import { h, useState } from './preact.js';
import { Labels } from './settings-labels.js';
import { Part } from './settings-part.js';
import { SavedTexts } from './settings-texts.js';

/** @typedef {import('./kanban-control.js').Known} Known */
/** @typedef {import('./kanban-control.js').Machine} Machine */

/**
 * What the page reads and changes.
 * @typedef {object} SettingsPorts
 * @property {Pick<import('./look.js').PageLook, 'chosen' | 'choose' | 'foldRail'>} look
 * @property {Pick<import('./send-key.js').SendKey, 'chosen' | 'choose'>} sends
 * @property {Pick<import('./editors.js').EditorChoice, 'chosen' | 'choose'>} editors
 * @property {Pick<import('./browser-alerts.js').BrowserAlerts, 'state' | 'toggle' | 'toggleSound'>} alerts
 * @property {import('./text-desk.js').TextDesk} texts
 * @property {import('./label-desk.js').LabelDesk} labels
 * @property {() => void} showHelp
 */

/** @type {readonly { value: import('./look.js').Theme, label: string }[]} */
const THEMES = Object.freeze([
  { value: 'system', label: 'As the system is' },
  { value: 'light', label: 'Light' },
  { value: 'dark', label: 'Dark' },
]);

/** @param {string} commandKey the name of the key held for a command on this keyboard */
const senders = (commandKey) => /** @type {const} */ ([
  { value: 'command', label: `${commandKey} Enter`, says: 'Enter makes a new line.' },
  { value: 'plain', label: 'Enter', says: `Shift Enter makes a new line. ${commandKey} Enter sends too.` },
]);

/**
 * One of a few.
 * @template {string} T
 * @param {{ legend: string, name: string, value: T, options: readonly { value: T, label: string, says?: string }[], pick: (value: T) => void }} props
 */
const oneOf = ({ legend, name, value, options, pick }) => h(
  'fieldset',
  { class: 'choices' },
  h('legend', {}, legend),
  options.map((option) => h(
    'label',
    { class: 'choice', key: option.value },
    h('input', { type: 'radio', name, value: option.value, checked: option.value === value, onChange: () => pick(option.value) }),
    h('span', {}, h('b', {}, option.label), option.says === undefined ? null : h('small', {}, option.says)),
  )),
);

/** @param {{ label: string, checked: boolean, disabled?: boolean, turn: () => void }} props */
const Switch = ({ label, checked, disabled = false, turn }) => h(
  'label',
  { class: 'check' },
  h('input', { type: 'checkbox', checked, disabled, onChange: turn }),
  label,
);

/** @param {{ account: import('./account.js').Account }} props */
const You = ({ account }) => h(
  Part,
  { id: 'settings-you', title: 'You', says: 'How this project knows you. It is not changed here.' },
  h('dl', { class: 'settings__facts' }, accountRows(account).map(({ label, value }) => h('div', { key: label }, h('dt', {}, label), h('dd', {}, value)))),
  h('p', {}, h(ToRun, { remedy: newToken(account) })),
  h('p', { class: 'hint' }, 'Your old tokens stop working then: you sign in again, here and on your machines, and link your notification channels again.'),
);

/** @param {{ look: SettingsPorts['look'] }} props */
function Appearance({ look }) {
  const { theme, isRailFolded } = look.chosen();
  return h(
    Part,
    { id: 'settings-look', title: 'Appearance', says: 'Kept in this browser, for all its tabs.' },
    oneOf({ legend: 'Colours', name: 'theme', value: theme, options: THEMES, pick: look.choose }),
    h(Switch, { label: 'Fold the left panel on wide screens', checked: isRailFolded, turn: () => look.foldRail(!isRailFolded) }),
  );
}

/** @type {readonly { value: import('./editors.js').EditorId, label: string }[]} */
const EDITOR_CHOICES = Object.freeze([
  { value: 'none', label: 'None' },
  ...(/** @type {(keyof typeof EDITORS)[]} */ (Object.keys(EDITORS))).map((value) => ({ value, label: EDITORS[value].name })),
]);

/** What is said when the browser refused to keep a choice. */
const NotKept = () => h('p', { class: 'field-error', role: 'alert' }, 'This browser keeps nothing for yw, so the choice was not made.');

/** @param {{ editors: SettingsPorts['editors'] }} props */
function Editor({ editors }) {
  const [unkept, setUnkept] = useState(false);
  return h(
    Part,
    {
      id: 'settings-editor',
      title: 'Editor',
      says: 'Kept in this browser, for all its tabs. The files of a run are opened on the computer this browser is on, so choose one if your runs work here too.',
    },
    oneOf({ legend: 'What opens the files of a run', name: 'editor', value: editors.chosen(), options: EDITOR_CHOICES, pick: (picked) => setUnkept(!editors.choose(picked)) }),
    unkept ? h(NotKept, {}) : null,
  );
}

/** @param {{ sends: SettingsPorts['sends'], commandKey: string, showHelp: () => void }} props */
function Keys({ sends, commandKey, showHelp }) {
  const [unkept, setUnkept] = useState(false);
  return h(
    Part,
    { id: 'settings-keys', title: 'Keys', says: 'Kept in this browser, for all its tabs.' },
    oneOf({
      legend: 'What sends a comment, an answer or a message',
      name: 'sends',
      value: sends.chosen(),
      options: senders(commandKey),
      pick: (picked) => setUnkept(!sends.choose(picked)),
    }),
    unkept ? h(NotKept, {}) : null,
    h('p', {}, h('button', { type: 'button', class: 'btn', onClick: showHelp }, 'Show the keys')),
  );
}

/** @param {{ alerts: SettingsPorts['alerts'] }} props */
function Alerts({ alerts }) {
  const { alerts: stand, sound, note } = alerts.state();
  const failed = (/** @type {unknown} */ error) => console.error('yw: the alerts could not be changed', error);
  return h(
    Part,
    { id: 'settings-alerts', title: 'Alerts', says: 'Kept for this tab, so that several tabs do not call you at once.' },
    h(Switch, {
      label: 'Call me when a run of mine stops, is ready or answered, or an agent asks me something',
      checked: stand === 'on',
      disabled: stand === 'unavailable' || stand === 'refused' || stand === 'asking',
      turn: () => alerts.toggle().catch(failed),
    }),
    h(Switch, { label: 'With a sound', checked: sound, disabled: stand !== 'on', turn: () => alerts.toggleSound().catch(failed) }),
    h('p', { class: 'hint', role: 'status' }, note),
  );
}

/** How many more runs a machine takes. @param {number} room */
const roomWords = (room) => (room === 0 ? 'Takes no more runs now' : `Takes ${room} more ${room === 1 ? 'run' : 'runs'} now`);

/** @param {{ machine: Machine }} props */
function MachineCard({ machine }) {
  const { host, repository, room, agents } = machine;
  const lack = lackOf(machine);
  return h(
    'li',
    { class: 'settings__machine' },
    h('h3', {}, `${host} · ${repository}`),
    h('p', { class: 'dim' }, roomWords(room)),
    lack === null ? null : h('p', { class: 'field-error' }, `There ${lack.says}, so a run could not open its pull request.`, h(ToRun, { remedy: lack.remedy })),
    agents.length === 0 ? null : h('dl', {}, agents.map((pair) => h(
      'div',
      { key: pair.profile ?? '' },
      h('dt', {}, pair.profile ?? 'As the machine is set'),
      h('dd', {}, pairWords(pair).map((line) => h('p', { key: line }, line))),
    ))),
  );
}

/** @type {Readonly<Record<Known['status'], string | null>>} */
const READ = Object.freeze({ reading: 'Looking which of your machines listen…', failed: 'Which of your machines listen is not known now.', shown: null });

/** @param {{ known: Known }} props */
function Machines({ known: { status, machines } }) {
  const read = READ[status];
  return h(
    Part,
    {
      id: 'settings-machines',
      title: 'My machines',
      says: 'What the checkouts that listen say of themselves. Their settings are in .git/yw/run.toml of each checkout and are changed there.',
    },
    read === null ? null : h('p', { role: 'status' }, read),
    status === 'shown' && machines.length === 0
      ? h('p', {}, 'None of your machines listens.', h(ToRun, { remedy: { words: 'To have one listen, run in its checkout:', command: LISTEN } }))
      : null,
    h('ul', { class: 'settings__machines' }, machines.map((machine) => h(MachineCard, { machine, key: machine.listener }))),
  );
}

/** @param {{ ports: SettingsPorts, account: import('./account.js').Account, known: Known, commandKey: string }} props */
export const SettingsView = ({ ports, account, known, commandKey }) => [
  h('div', { class: 'bar-top' }, h('h1', { tabIndex: -1 }, 'Settings')),
  h(
    'div',
    { class: 'settings__body' },
    h(You, { account }),
    h(Appearance, { look: ports.look }),
    h(Keys, { sends: ports.sends, commandKey, showHelp: ports.showHelp }),
    h(Editor, { editors: ports.editors }),
    h(Alerts, { alerts: ports.alerts }),
    h(SavedTexts, { desk: ports.texts }),
    h(Labels, { desk: ports.labels }),
    h(Machines, { known }),
  ),
];
