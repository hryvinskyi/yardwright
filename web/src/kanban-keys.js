// @ts-check
/**
 * The keys of the board: arrows or `h` `j` `k` `l` go from card to card, or from row to row. Up and down,
 * `j` and `k` mark the cards on the way while Shift is held; `x` marks one and the command key with `a`
 * all of them. `m` opens the places the card can go to, or goes to what can be done with the marked ones,
 * `n` starts a new item, and `Escape` takes a refusal away, and then the marks. They do nothing while
 * something is typed or lies over the board. A key that is held goes on along the cards; any other one
 * acts once.
 */

import { RUNS, drawnAt, drawnLinks, focusedLink, itemOf, placesIn, rowOf } from './kanban-focus.js';
import { WALK_KEYS, walkTo } from './kanban-walk.js';
import { keyName, keySign } from './key-name.js';
import { isElsewhere } from './key-taken.js';
import { tr } from './translate.js';

/**
 * What the keys act on.
 * @typedef {object} KeyBoard
 * @property {HTMLElement} root
 * @property {import('./kanban-store.js').Kanban} kanban
 * @property {boolean} writable
 * @property {(menu: import('./kanban-card-parts.js').OpenMenu) => void} openMenu
 */

/**
 * What a key does; it answers whether it used the key, so that the browser leaves it alone.
 * @typedef {(board: KeyBoard) => boolean} KeyAction
 */

/** What is held with a key, as its name begins. */
const SHIFT = 'Shift+';
const COMMAND = 'Command+';

/** The keys that go along a column or the list, where cards stand one after another. */
const ALONG = ['ArrowDown', 'j', 'ArrowUp', 'k'];

/** What is drawn one after another on the board. @param {HTMLElement} root */
const runsOf = (root) => Array.from(root.querySelectorAll(RUNS));

/**
 * Going to the card a key leads to.
 * @param {string} key
 * @returns {KeyAction}
 */
const walk = (key) => ({ root }) => {
  const to = walkTo(runsOf(root).map((run) => drawnLinks(run)), focusedLink(), key);
  to?.focus();
  return to !== null;
};

/**
 * Going to the card a key leads to, with the marks of a range that reaches there. While no card has the
 * focus there is nowhere to mark from, and the key goes to the first one as it does without Shift.
 * @param {string} key
 * @returns {KeyAction}
 */
const reach = (key) => (board) => {
  const { kanban } = board;
  const along = key.slice(SHIFT.length);
  const from = focusedLink();
  const run = from?.closest(RUNS) ?? null;
  const to = run === null ? null : walkTo([drawnLinks(run)], from, along);
  if (from === null || run === null || to === null) {
    return walk(along)(board);
  }
  to.focus();
  kanban.markTo(placesIn(run), drawnAt(to).key, drawnAt(from).key);
  return true;
};

/**
 * Keys that do one thing.
 * @typedef {object} BoardKey
 * @property {readonly string[]} keys
 * @property {string} words what the list of the keys says of it
 * @property {string} [reading] what it says where nothing can be changed, when that is something else
 * @property {boolean} [changes] whether it is of use only where something can be changed
 * @property {boolean} [goesOn] whether it goes on for as long as it is held
 * @property {(key: string) => KeyAction} act
 */

/** @type {readonly BoardKey[]} */
const BOARD_KEYS = Object.freeze([
  { keys: WALK_KEYS, words: tr('Go from card to card'), goesOn: true, act: walk },
  {
    keys: ['x'],
    words: tr('Mark the card, to do one thing with several'),
    changes: true,
    act: () => ({ kanban }) => {
      const link = focusedLink();
      if (link !== null) {
        kanban.mark(drawnAt(link));
      }
      return link !== null;
    },
  },
  { keys: ALONG.map((key) => `${SHIFT}${key}`), words: tr('Mark the cards on the way'), changes: true, goesOn: true, act: reach },
  {
    keys: [`${COMMAND}a`],
    words: tr('Mark every card shown, once a card has the focus'),
    changes: true,
    act: () => ({ root, kanban }) => {
      const isMeant = focusedLink() !== null || kanban.state().marks.ids.size > 0;
      if (isMeant) {
        kanban.markAll(runsOf(root).flatMap(placesIn));
      }
      return isMeant;
    },
  },
  {
    keys: ['m'],
    words: tr('Show where the card can go, or what can be done with the marked ones'),
    changes: true,
    act: () => ({ root, openMenu }) => {
      const first = root.querySelector('.mark-bar .acts button');
      if (first instanceof HTMLElement) {
        first.focus();
        return true;
      }
      const link = focusedLink();
      const button = link?.closest('.card, .row')?.querySelector('.card__more');
      if (link === null || !(button instanceof HTMLElement)) {
        return false;
      }
      openMenu({ id: itemOf(link), row: rowOf(link), kind: 'moves', button });
      return true;
    },
  },
  {
    keys: ['n'],
    words: tr('Start a new item'),
    changes: true,
    act: () => ({ kanban }) => {
      kanban.ask('new', null);
      return true;
    },
  },
  {
    keys: ['Escape'],
    words: tr('Close what is open over the board, then take the marks away'),
    reading: tr('Close what is open over the board'),
    act: () => ({ kanban }) => {
      const { refused, marks } = kanban.state();
      if (refused === null && marks.ids.size > 0) {
        kanban.clearMarks();
      } else {
        kanban.settle();
      }
      return false;
    },
  },
]);

/** The keys that work now. @param {boolean} writable */
const working = (writable) => BOARD_KEYS.filter(({ changes = false }) => writable || !changes);

/**
 * A key as the list of the keys shows it.
 * @param {string} name
 * @param {string} commandKey the name of the key held for a command on this keyboard
 * @returns {string}
 */
function shownAs(name, commandKey) {
  const held = [SHIFT, COMMAND].find((one) => name.startsWith(one));
  const key = held === undefined ? name : name.slice(held.length);
  return held === undefined ? keySign(key) : `${held === SHIFT ? 'Shift' : commandKey} ${key.length === 1 ? key.toUpperCase() : keySign(key)}`;
}

/**
 * What the list of the keys says of the board's.
 * @param {boolean} writable
 * @param {string} commandKey the name of the key held for a command on this keyboard
 * @returns {import('./key-help-view.js').KeyGroup}
 */
export const boardKeyGroup = (writable, commandKey) => ({
  title: tr('On the board'),
  rows: working(writable).map(({ keys, words, reading = words }) => ({
    keys: keys.map((name) => shownAs(name, commandKey)),
    words: writable ? words : reading,
  })),
});

/**
 * The key pressed with what is held with it. A letter is the same one while Caps Lock is on.
 * @param {KeyboardEvent} event
 * @returns {string}
 */
function pressedKey(event) {
  const name = keyName(event);
  return `${event.metaKey || event.ctrlKey ? COMMAND : ''}${event.shiftKey ? SHIFT : ''}${name.length === 1 ? name.toLowerCase() : name}`;
}

/**
 * @param {KeyBoard} board
 * @returns {(event: KeyboardEvent) => void}
 */
export const boardKeys = (board) => (event) => {
  const inRail = event.target instanceof Element && event.target.closest('.rail') !== null;
  if (inRail || event.altKey || isElsewhere(event, document)) {
    return;
  }
  const pressed = pressedKey(event);
  // An arrow goes from card to card with Shift too, where it marks nothing on the way.
  const names = [pressed, pressed.replace(`${SHIFT}Arrow`, 'Arrow')];
  const [meant] = names.flatMap((name) => working(board.writable).filter(({ keys }) => keys.includes(name))
    .map(({ goesOn = false, act }) => (event.repeat && !goesOn ? () => true : act(name))));
  if (meant?.(board) === true) {
    event.preventDefault();
  }
};
