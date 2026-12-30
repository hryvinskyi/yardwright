// @ts-check
/** What can be done on every page: go to a screen, write a new item, have the pages look otherwise. */

import { LEAD } from './key-sequence.js';
import { goLinks } from './page-keys.js';
import { tr } from './translate.js';

/** @typedef {import('./palette-commands.js').Command} Command */

/** Where it is told what the releases brought. */
const RELEASES = '/ui/new';

/** The colours to choose. @type {readonly { theme: import('./look.js').Theme, label: string }[]} */
const THEMES = Object.freeze([
  { theme: 'light', label: tr('Use light colours') },
  { theme: 'dark', label: tr('Use dark colours') },
  { theme: 'system', label: tr('Use the colours of the system') },
]);

/**
 * @param {HTMLElement} app the `.app` element
 * @param {object} deps
 * @param {Pick<import('./look.js').PageLook, 'chosen' | 'choose' | 'foldRail'>} deps.look
 * @param {() => void} deps.showHelp
 * @param {(href: string) => void} deps.open
 * @returns {readonly Command[]}
 */
export function pageCommands(app, { look, showHelp, open }) {
  const { newItem } = app.dataset;
  const { theme, isRailFolded } = look.chosen();
  return [
    ...(newItem === undefined ? [] : [{ label: tr('New item'), run: () => open(newItem) }]),
    ...goLinks(app).map(({ href, letter, name }) => ({ label: tr('Go to {name}', { name }), key: `${LEAD} ${letter}`, run: () => open(href) })),
    { label: tr('Show the keys'), also: tr('shortcuts help'), key: '?', run: showHelp },
    { label: tr('See what is new in yw'), also: tr('release version changelog'), run: () => open(RELEASES) },
    ...THEMES.filter((one) => one.theme !== theme).map((one) => ({
      label: one.label,
      also: tr('theme appearance'),
      run: () => look.choose(one.theme),
    })),
    {
      label: isRailFolded ? tr('Show the left panel') : tr('Fold the left panel'),
      also: tr('sidebar rail'),
      run: () => look.foldRail(!isRailFolded),
    },
  ];
}
