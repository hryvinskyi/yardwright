// @ts-check
/**
 * One thing done with all the marked cards it can be done with. Each item gets a request of its own,
 * one after another in the order of the board, so a refusal is about one item and stops nothing else.
 * The board is read again meanwhile, so what is sent, and what is said of each item, is of the cards as
 * they were when the form was sent. What is done loses its mark; what is not keeps it, with the reason,
 * until the form is sent again or put away. An item that is so already is not asked to change. Where no
 * answer comes, or nothing can be sent, the rest is not sent. A hold sent again as it was goes under the key
 * it went under, so an item is never held twice for a lost answer.
 */

import { BROKEN, LOOK_FIRST, SESSION_ENDED, isUnmoved, refusalText } from './kanban-outcomes.js';
import { focusOn } from './kanban-place.js';
import { actOf, markedCards, picksOf, sorted } from './kanban-together.js';
import { isUnsent } from './server-door.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-filled.js').Filled} Filled */
/** @typedef {import('./kanban-state.js').KanbanState} KanbanState */
/** @typedef {import('./kanban-together.js').Act} Act */
/** @typedef {import('./kanban-together.js').LeftOut} LeftOut */

/**
 * The form of an action that is done with several cards.
 * @typedef {object} Together
 * @property {import('./kanban-together.js').ActId} act
 * @property {import('./kanban-together.js').Picks} picks what it is about of each card, as the form was opened
 * @property {ReturnType<typeof sorted> & { at: number, stopping: boolean } | null} sending the cards it is
 *   being done with, those it leaves out, and which of the former the request on its way is about, from 1
 * @property {readonly LeftOut[]} undone the cards it was not done with when it was sent last
 * @property {string} said what was done then
 * @property {string} why what ended that sending before its end; `''` when nothing did
 */

/** What a person reads of an item that was not where the board showed it. */
const UNMOVED = tr('Nothing changed: somebody moved it meanwhile.');

/** What a person reads of those that were asked for and not changed. @param {number} count */
const unchanged = (count) => trCount('1 item stays as it was.', '{count} items stay as they were.', count);

/** What a person reads of an item whose turn did not come. */
const NOT_SENT = tr('Not sent.');

/** @param {number} rest */
const unsentText = (rest) => trCount('1 item was not sent.', '{count} items were not sent.', rest);

/**
 * What ended a sending before its end.
 * @type {Readonly<Record<'stopped' | 'unconnected' | 'lost' | 'signed-out', (rest: number) => string>>}
 */
const ENDED = Object.freeze({
  stopped: (rest) => `${tr('Stopped.')} ${unsentText(rest)}`,
  unconnected: (rest) => `${tr('There was no connection.')} ${unsentText(rest)}`,
  lost: (rest) => (rest === 0 ? '' : tr('The rest were not sent.')),
  'signed-out': () => SESSION_ENDED,
});

/**
 * How a sending went.
 * @typedef {{ done: number, undone: readonly LeftOut[], end: keyof typeof ENDED | null }} Outcome
 */

/**
 * @param {object} deps
 * @param {() => KanbanState} deps.state
 * @param {(change: Partial<KanbanState>) => void} deps.set
 * @param {(change: import('./kanban-gateway.js').Change) => Promise<import('./kanban-gateway.js').ChangeOutcome>} deps.deliver
 * @param {() => Promise<unknown>} deps.refresh
 * @param {(items: readonly number[]) => void} deps.unmark
 * @param {() => string} deps.newKey a name nobody else gives to a sending
 * @param {(words: string) => void} deps.say
 * @param {() => void} deps.onSignedOut
 */
export function createTogether({ state, set, deliver, refresh, unmark, newKey, say, onSignedOut }) {
  /** The keys of what went for an item and is not known to be made, by all that was asked. @type {Map<string, string>} */
  const unmade = new Map();
  /** Which form is open: one that was opened after another is not that one. */
  let turn = 0;

  /** @param {Partial<Together>} change */
  const show = (change) => {
    const { together } = state();
    if (together !== null) {
      set({ together: { ...together, ...change } });
    }
  };

  /**
   * Sends a change: what makes something new, under the key of its sending until it is made.
   * @param {import('./kanban-requests.js').Change} asked
   * @returns {Promise<import('./kanban-gateway.js').ChangeOutcome>}
   */
  const sendOf = async ({ makes, ...change }) => {
    if (makes === undefined) {
      return deliver(change);
    }
    const told = JSON.stringify(change);
    const key = unmade.get(told) ?? newKey();
    unmade.set(told, key);
    const answer = await deliver({ ...change, body: { ...change.body, key } });
    if (answer.kind === 'ok') {
      unmade.delete(told);
    }
    return answer;
  };

  /**
   * Asks for the change of one item: why it is not made, `null` when it is, and what ends the sending.
   * @param {Act} act
   * @param {Card} card
   * @param {Filled} filled
   * @param {string} pick
   * @returns {Promise<{ why: string | null, end: 'unconnected' | 'lost' | 'signed-out' | null }>}
   */
  const ask = async (act, card, filled, pick) => {
    const already = act.already?.(card, filled) ?? null;
    if (already !== null) {
      return { why: already, end: null };
    }
    const change = act.change(card, filled, pick);
    if (change === null) {
      return { why: UNMOVED, end: null };
    }
    const answer = await sendOf(change);
    if (answer.kind === 'unknown') {
      return { why: LOOK_FIRST, end: 'lost' };
    }
    if (answer.kind === 'signed-out') {
      return { why: NOT_SENT, end: 'signed-out' };
    }
    if (answer.kind === 'refused') {
      return isUnsent(answer) ? { why: NOT_SENT, end: 'unconnected' } : { why: refusalText(answer), end: null };
    }
    return { why: isUnmoved(answer.body) ? UNMOVED : null, end: null };
  };

  /**
   * Asks for the change of each card in turn, for as long as nothing ends it.
   * @param {Act} act
   * @param {readonly Card[]} takes
   * @param {Filled} filled
   * @param {{ picks: import('./kanban-together.js').Picks, goesOn: () => boolean }} given
   * @returns {Promise<Outcome>}
   */
  const each = async (act, takes, filled, { picks, goesOn }) => {
    /** @type {LeftOut[]} */
    const undone = [];
    for (const [at, card] of takes.entries()) {
      const { sending } = state().together ?? { sending: null };
      if (sending === null || !goesOn()) {
        return { done: at - undone.length, undone: [...undone, ...unsent(takes, at)], end: 'stopped' };
      }
      show({ sending: { ...sending, at: at + 1 } });
      const { why, end } = await ask(act, card, filled, picks.get(card.id) ?? '');
      if (why === null) {
        unmark([card.id]);
      } else {
        undone.push({ card, why });
      }
      if (end !== null) {
        return { done: at + 1 - undone.length, undone: [...undone, ...unsent(takes, at + 1)], end };
      }
    }
    return { done: takes.length - undone.length, undone, end: null };
  };

  /** @param {readonly Card[]} takes @param {number} from @returns {readonly LeftOut[]} */
  const unsent = (takes, from) => takes.slice(from).map((card) => ({ card, why: NOT_SENT }));

  return {
    /** Opens the form of an action for the marked cards. @param {import('./kanban-together.js').ActId} id */
    startTogether(id) {
      turn += 1;
      const picks = picksOf(actOf(id), markedCards(state()));
      set({ together: { act: id, picks, sending: null, undone: [], said: '', why: '' }, asked: null, refused: null });
    },

    /** Puts the form away; while it is being sent, sends nothing after the request on its way instead. */
    endTogether() {
      const { together } = state();
      if (together?.sending) {
        show({ sending: { ...together.sending, stopping: true } });
      } else if (together !== null) {
        set({ together: null });
      }
    },

    /**
     * Does the action of the open form with every marked card it can be done with, reads the board
     * again, and puts the form away once nothing is left to say in it. When a window was opened in its
     * place meanwhile, nothing more is sent, and the board says how far it came.
     * @param {Filled} filled
     */
    async sendTogether(filled) {
      const { together } = state();
      if (together === null || together.sending !== null) {
        return;
      }
      const act = actOf(together.act);
      const { picks } = together;
      const { takes, leaves } = sorted(act, markedCards(state()), picks);
      const sentBy = turn;
      const isOpen = () => turn === sentBy && state().together !== null;
      const goesOn = () => isOpen() && state().together?.sending?.stopping === false;
      show({ sending: { takes, leaves, at: 1, stopping: false }, undone: [], said: '', why: '' });
      /** @type {Outcome} */
      let outcome;
      try {
        outcome = await each(act, takes, filled, { picks, goesOn });
        if (outcome.end === 'signed-out') {
          onSignedOut();
        } else {
          await refresh();
        }
      } catch (error) {
        if (isOpen()) {
          show({ sending: null, why: BROKEN });
        }
        throw error;
      }
      const { done, undone, end } = outcome;
      const said = done === 0 ? '' : act.said(done, filled);
      const stay = end === null && undone.length > 0 ? unchanged(undone.length) : '';
      const why = end === null ? '' : ENDED[end](undone.filter((one) => one.why === NOT_SENT).length);
      if (isOpen() && undone.length > 0) {
        show({ sending: null, undone, said: [said, stay].filter((words) => words !== '').join(' '), why });
        return;
      }
      if (isOpen()) {
        const next = markedCards(state())[0] ?? takes[0];
        set({ together: null, ...focusOn(state(), next?.id ?? 0) });
      }
      const refused = undone.filter((one) => one.why !== NOT_SENT).map(({ card, why: words }) => `${card.ticket.label}: ${words}`);
      say([said, ...refused, why].filter((words) => words !== '').join(' '));
    },
  };
}
