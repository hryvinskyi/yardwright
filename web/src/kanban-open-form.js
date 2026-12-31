// @ts-check
/**
 * The form a person asked for over the board, from the moment it opens until it is sent or put away,
 * and the move that was refused in place of one. One form is open at a time.
 */

import { ASKS_MACHINE, MEANT, READ_FOR, THEN, followedBy } from './kanban-asked.js';
import { pickedIn } from './kanban-filled.js';
import { planMove } from './kanban-moves.js';
import { startedFrom } from './kanban-new-item.js';
import { createdItem } from './kanban-outcomes.js';
import { focusOn } from './kanban-place.js';

/** @typedef {import('./kanban-requests.js').Ask} Ask */
/** @typedef {import('./kanban-state.js').KanbanState} KanbanState */

/**
 * @param {object} deps
 * @param {() => KanbanState} deps.state
 * @param {(change: Partial<KanbanState>) => void} deps.set
 * @param {(id: number) => import('./kanban-cards.js').Card | null} deps.card
 * @param {() => Promise<unknown>} deps.readMachines
 * @param {(item: number) => void} deps.readBrief reads what an item says, for the form that shows it
 * @param {ReturnType<typeof import('./kanban-sending.js').createSending>['send']} deps.send
 */
export function createOpenForm({ state, set, card, readMachines, readBrief, send }) {
  /**
   * The form of a request. Which hold it lifts, or which run it is about, is settled here, so the form
   * never turns to another when the card does meanwhile: the one that was picked, or else the one the
   * card shows now. What an item says is forgotten before the form that shows it is first drawn. What
   * the machines do is not: until `looked`, the state has it as it was read for something else.
   * @param {Ask} ask
   * @param {number | null} id
   * @param {string} [pick]
   */
  const open = (ask, id, pick = '') => {
    const about = pick === '' && id !== null ? card(id) : null;
    const read = READ_FOR[ask]?.(id, pick) ?? null;
    if (read !== null) {
      readBrief(read);
    }
    const asked = { ask, id, pick: about === null ? pick : MEANT[ask]?.(about) ?? pick };
    set({ asked, together: null, looked: false, refused: null });
    if (ASKS_MACHINE.has(ask)) {
      readMachines().then(() => {
        if (state().asked === asked) {
          set({ looked: true });
        }
      });
    }
  };

  /**
   * Sends a filled form, and right after it what is to follow it, both for the dialog that was open at the
   * press. Once all of that is made, closes that dialog, and one opened again for it meanwhile unless
   * something else was picked with that one than was sent, and gives the focus to the card it was about. When
   * only what follows was refused, the dialog stays for it.
   * @param {KanbanState['asked']} sender the form that was open at the press
   * @param {Ask} ask
   * @param {import('./kanban-requests.js').Subject | null} subject the item it is about; none for a new one
   * @param {import('./kanban-filled.js').Filled} filled
   * @param {readonly import('./kanban-requests.js').Similar[]} similar the items it answers about
   * @param {string} [pick] what was picked with it
   * @returns {Promise<import('./kanban-sending.js').Sent>}
   */
  const sendFrom = async (sender, ask, subject, filled, similar, pick = '') => {
    const sent = await send(ask, subject, filled, similar, pick);
    const next = followedBy(ask, filled);
    if (sent.kind === 'done' && next !== undefined) {
      return sendFrom(sender, next, subject, filled, [], pickedIn(next, filled));
    }
    const { asked: form } = state();
    const isOfForm = form !== null && (form.ask === ask || THEN[form.ask] === ask) && form.id === (subject?.id ?? null);
    const answered = form === sender || (form?.pick === '' && form.id !== null) || (form !== null && form.pick === pickedIn(form.ask, filled));
    if (sent.kind === 'done' && isOfForm && answered) {
      set({ asked: null, ...focusOn(state(), subject?.id ?? createdItem(sent.body)) });
    }
    return sent;
  };

  return {
    /** Opens the form of a request. */
    ask: open,

    /** Closes the form and gives the focus back to the card it was about, or that a new item was started from. */
    dismiss() {
      const { asked } = state();
      const id = asked?.id ?? startedFrom(asked?.pick ?? '');
      set({ asked: null, ...(id === null ? {} : focusOn(state(), id)) });
    },

    /**
     * Asks for what putting a card into a column means, or says why it cannot be put there.
     * @param {number} id
     * @param {import('./kanban-cards.js').ColumnId} to
     * @param {string} [place] where in the queue it was dropped, which only a reorder asks about
     */
    move(id, to, place = '') {
      const moved = card(id);
      if (moved === null) {
        return;
      }
      const plan = planMove(moved, to);
      if (plan.ok) {
        open(plan.request, id, plan.request === 'reorder' ? place : '');
      } else {
        set({ asked: null, together: null, refused: { id, why: plan.why, next: plan.next } });
      }
    },

    /** Takes the refusal away and gives the focus back to its card. */
    settle() {
      const { refused } = state();
      if (refused !== null) {
        set({ refused: null, ...focusOn(state(), refused.id) });
      }
    },

    /**
     * Sends a filled form.
     * @param {Ask} ask
     * @param {import('./kanban-requests.js').Subject | null} subject
     * @param {import('./kanban-filled.js').Filled} filled
     * @param {readonly import('./kanban-requests.js').Similar[]} similar
     * @param {string} [pick]
     */
    send: (ask, subject, filled, similar, pick) => sendFrom(state().asked, ask, subject, filled, similar, pick),
  };
}
