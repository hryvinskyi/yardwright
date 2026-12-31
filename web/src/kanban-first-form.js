// @ts-check
/**
 * The form that a page of the board is opened with, when its address asks for one: of a new item, or of another
 * run like one that is over. The address asks once: read again, it shows the page alone.
 */

import { addressOf, asksForNew, placeOf } from './kanban-filter.js';
import { planMove } from './kanban-moves.js';
import { mayAsk } from './kanban-next-steps.js';
import { pathOf } from './kanban-paths.js';
import { isAtWork } from './kanban-runs.js';
import { likePicked } from './kanban-start-like.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-store.js').Kanban} Kanban */
/** @typedef {import('./kanban-cards.js').Card} Card */

/** What of the address names the run that another is to be like. */
const LIKE = 'like';

/**
 * The address of an item over which the form of another run like one opens.
 * @param {number} item
 * @param {string} run
 */
export const likeAddress = (item, run) => `${pathOf({ item, part: null })}?${new URLSearchParams({ [LIKE]: run })}`;

/**
 * Why no other run of an item can be started now; `null` when one can.
 * @param {number} id
 * @param {Card | null} card
 * @returns {string | null}
 */
function notFree(id, card) {
  if (card !== null && mayAsk(card, 'start')) {
    return null;
  }
  const { claim = null, done = null } = card ?? {};
  if (done !== null) {
    return tr('#{id} is completed, so no other run of it is started.', { id });
  }
  if (claim !== null) {
    return claim.mine
      ? tr('You hold #{id}, so no other run of it is started.', { id })
      : tr('{handle} holds #{id}, so no other run of it is started.', { handle: claim.holder.handle, id });
  }
  const plan = card === null ? null : planMove(card, 'working');
  return `${tr('No other run of #{id} is started now.', { id })} ${plan === null ? tr('It is not on the board.') : plan.ok ? '' : plan.why}`.trimEnd();
}

/**
 * Opens the form of a new item once the board is read; answers whether that is settled.
 * @param {Kanban} kanban
 */
const forNew = (kanban) => {
  const { board, asked } = kanban.state();
  if (board === null) {
    return false;
  }
  if (board.writable && asked === null) {
    kanban.ask('new', null);
  }
  return true;
};

/**
 * Opens the form of another run like `run` once the board and the item are read, or says why it cannot be
 * started; answers whether that is settled. A window the person closed meanwhile asks for nothing more.
 * @param {string} run
 * @param {number} id
 * @returns {(kanban: Kanban) => boolean}
 */
const forLike = (run, id) => (kanban) => {
  const { board, opened, asked } = kanban.state();
  if (opened?.id !== id || opened.status === 'missing' || asked !== null) {
    return true;
  }
  if (board === null || opened.item === null) {
    return false;
  }
  if (!board.writable) {
    return true;
  }
  const isThere = opened.item.runs.some((one) => one.mine && one.run === run && !isAtWork(one.standing));
  const why = notFree(id, kanban.card(id)) ?? (isThere ? null : tr('No run of yours by that number is over on #{id}.', { id }));
  if (why === null) {
    kanban.ask('claim', id, likePicked(run));
  } else {
    kanban.say(why);
  }
  return true;
};

/**
 * What opens the form that an address asks for; `null` when it asks for none.
 * @param {string} href
 */
function formAsked(href) {
  const run = new URL(href).searchParams.get(LIKE);
  const { spot } = placeOf(href);
  if (run !== null && spot !== null) {
    return forLike(run, spot.item);
  }
  return asksForNew(href) ? forNew : null;
}

/**
 * Opens the form that the address of the page asks for, as soon as what it stands on is read. A board that could
 * not be read keeps the wish until it was.
 * @param {Kanban} kanban
 * @param {{ href: () => string, replace: (path: string) => void }} address
 */
export function openFirstForm(kanban, address) {
  const settle = formAsked(address.href());
  if (settle === null) {
    return;
  }
  address.replace(addressOf(placeOf(address.href())));
  let isSettled = false;
  const leave = kanban.subscribe(() => {
    if (isSettled) {
      return;
    }
    // Opening the form is a change that is told here too.
    isSettled = true;
    isSettled = settle(kanban);
    if (isSettled) {
      leave();
    }
  });
}
