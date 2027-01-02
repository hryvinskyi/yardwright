// @ts-check
/**
 * The page of the settings: who the person is for the project, how the pages look, which key sends what
 * is typed, which editor files are opened in, what calls the person, what the browser keeps of all that, which
 * yw the server runs and where a problem with it is reported, the mail address that signs the person in, the texts the person saved, the labels of the
 * project, and what the person's machines are set to. Each choice acts at once; only a text, a label and what
 * a machine's runs do are saved.
 *
 * What the server is asked for stands last: it grows when the answer comes, and so moves nothing that a
 * link from another page led to.
 */

import { accountRows, newToken } from './account.js';
import { ToRun } from './kanban-claim-agents.js';
import { h, useState } from './preact.js';
import { Browser } from './settings-browser.js';
import { NotKept, oneOf } from './settings-choices.js';
import { Editor } from './settings-editor.js';
import { Labels } from './settings-labels.js';
import { PageLanguage } from './settings-language.js';
import { Machines } from './settings-machines.js';
import { Mail } from './settings-mail.js';
import { Part } from './settings-part.js';
import { Problems } from './settings-report.js';
import { SavedTexts } from './settings-texts.js';
import { tr, trOf } from './translate.js';

/** @typedef {import('./kanban-control.js').Known} Known */

/**
 * What the page reads and changes.
 * @typedef {object} SettingsPorts
 * @property {Pick<import('./look.js').PageLook, 'chosen' | 'choose' | 'foldRail'>} look
 * @property {import('./settings-language.js').Language} language
 * @property {Pick<import('./first-steps-kept.js').CardChoice, 'chosen' | 'choose'>} firstSteps
 * @property {Pick<import('./send-key.js').SendKey, 'chosen' | 'choose'>} sends
 * @property {import('./settings-editor.js').Editors} editors
 * @property {import('./settings-machine-place.js').Places} places
 * @property {Pick<import('./browser-alerts.js').BrowserAlerts, 'state' | 'toggle' | 'toggleSound'>} alerts
 * @property {import('./settings-browser.js').Kept} kept
 * @property {import('./problem-report.js').ProblemReport} report
 * @property {import('./mail-desk.js').MailDesk | null} mail `null` where the server signs nobody in by mail
 * @property {import('./text-desk.js').TextDesk} texts
 * @property {import('./label-desk.js').LabelDesk} labels
 * @property {import('./machine-setup-desk.js').SetupDesk} setups
 * @property {import('./machine-commands-desk.js').CommandsDesk} commands
 * @property {import('./machine-pipelines-desk.js').PipelinesDesk} pipelines
 * @property {import('./machine-pool-desk.js').PoolDesk} pools
 * @property {import('./machine-tools-desk.js').ToolsDesk} tools
 * @property {import('./machine-project-desk.js').ProjectDesk} projects
 * @property {import('./machine-check-desk.js').CheckDesk} checks
 * @property {import('./machine-end-desk.js').EndDesk} ends
 * @property {Pick<import('./release-news.js').ReleaseNews, 'release' | 'isNew'>} releases
 * @property {() => void} showHelp
 */

/** @type {readonly { value: import('./look.js').Theme, label: string }[]} */
const THEMES = Object.freeze([
  { value: 'system', label: tr('As the system is') },
  { value: 'light', label: tr('Light') },
  { value: 'dark', label: tr('Dark') },
]);

/** @param {string} commandKey the name of the key held for a command on this keyboard */
const senders = (commandKey) => /** @type {const} */ ([
  { value: 'command', label: `${commandKey} Enter`, says: tr('Enter makes a new line.') },
  { value: 'plain', label: 'Enter', says: tr('Shift Enter makes a new line. {commandKey} Enter sends too.', { commandKey }) },
]);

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
  { id: 'settings-you', title: tr('You'), says: tr('How this project knows you. It is not changed here.') },
  h('dl', { class: 'settings__facts' }, accountRows(account).map(({ label, value }) => h('div', { key: label }, h('dt', {}, label), h('dd', {}, value)))),
  h('p', {}, h(ToRun, { remedy: newToken(account) })),
  h('p', { class: 'hint' }, tr('Your old tokens stop working then: you sign in again, here and on your machines, and link your notification channels again.')),
);

/** @param {Pick<SettingsPorts, 'look' | 'language' | 'firstSteps'>} props */
function Appearance({ look, language, firstSteps }) {
  const [unkept, setUnkept] = useState(false);
  const { theme, isRailFolded } = look.chosen();
  const isLed = firstSteps.chosen() === 'shown';
  return h(
    Part,
    { id: 'settings-look', title: tr('Appearance'), says: tr('Kept in this browser, for all its tabs.') },
    oneOf({ legend: tr('Colours'), name: 'theme', value: theme, options: THEMES, pick: look.choose }),
    h(PageLanguage, { language }),
    h(Switch, { label: tr('Fold the left panel on wide screens'), checked: isRailFolded, turn: () => look.foldRail(!isRailFolded) }),
    h(Switch, {
      label: tr('Show the first steps on Now until each is taken'),
      checked: isLed,
      turn: () => setUnkept(!firstSteps.choose(isLed ? 'hidden' : 'shown')),
    }),
    unkept ? h(NotKept, {}) : null,
  );
}

/** @param {{ sends: SettingsPorts['sends'], commandKey: string, showHelp: () => void }} props */
function Keys({ sends, commandKey, showHelp }) {
  const [unkept, setUnkept] = useState(false);
  return h(
    Part,
    { id: 'settings-keys', title: tr('Keys'), says: tr('Kept in this browser, for all its tabs.') },
    oneOf({
      legend: tr('What sends a comment, an answer or a message'),
      name: 'sends',
      value: sends.chosen(),
      options: senders(commandKey),
      pick: (picked) => setUnkept(!sends.choose(picked)),
    }),
    unkept ? h(NotKept, {}) : null,
    h('p', {}, h('button', { type: 'button', class: 'btn', onClick: showHelp }, tr('Show the keys'))),
  );
}

/** @param {{ alerts: SettingsPorts['alerts'] }} props */
function Alerts({ alerts }) {
  const { alerts: stand, sound, note } = alerts.state();
  const failed = (/** @type {unknown} */ error) => console.error('yw: the alerts could not be changed', error);
  return h(
    Part,
    { id: 'settings-alerts', title: tr('Alerts'), says: tr('Kept for this tab, so that several tabs do not call you at once.') },
    h(Switch, {
      label: tr('Call me when a run of mine stops, is ready or answered, or an agent asks me something'),
      checked: stand === 'on',
      disabled: stand === 'unavailable' || stand === 'refused' || stand === 'asking',
      turn: () => alerts.toggle().catch(failed),
    }),
    h(Switch, { label: tr('With a sound'), checked: sound, disabled: stand !== 'on', turn: () => alerts.toggleSound().catch(failed) }),
    h('p', { class: 'hint', role: 'status' }, note),
  );
}

/** @param {Pick<SettingsPorts, 'releases'>} props */
const Release = ({ releases }) => h(
  Part,
  { id: 'settings-release', title: trOf('of yw', 'Release'), says: tr('This server runs yw {release}.', { release: releases.release }) },
  h('p', {}, h('a', { class: 'lnk lnk--named', href: '/ui/new' }, tr('What is new')), releases.isNew() ? h('span', { class: 'hint' }, ` · ${tr('not read yet')}`) : null),
);

/** @param {{ ports: SettingsPorts, account: import('./account.js').Account, known: Known, commandKey: string }} props */
export const SettingsView = ({ ports, account, known, commandKey }) => [
  h('div', { class: 'bar-top' }, h('h1', { tabIndex: -1 }, tr('Settings'))),
  h(
    'div',
    { class: 'settings__body' },
    h(You, { account }),
    h(Appearance, ports),
    h(Keys, { sends: ports.sends, commandKey, showHelp: ports.showHelp }),
    h(Editor, { editors: ports.editors }),
    h(Alerts, { alerts: ports.alerts }),
    h(Browser, { kept: ports.kept }),
    h(Release, { releases: ports.releases }),
    h(Problems, { report: ports.report }),
    ports.mail === null ? null : h(Mail, { desk: ports.mail }),
    h(SavedTexts, { desk: ports.texts }),
    h(Labels, { desk: ports.labels }),
    h(Machines, { known, account, desks: ports, places: ports.places }),
  ),
];
