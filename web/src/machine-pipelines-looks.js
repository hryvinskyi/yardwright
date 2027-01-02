// @ts-check
/**
 * What a machine says of the drafts of its pipelines. It reads the one in a form each time the person stops typing,
 * so what it said last is of that draft or of an earlier one.
 */

import { NO_CODE } from './machine-codes.js';
import { asksNothing, supposedOf, wantedOf } from './machine-pipelines-form.js';

/** @typedef {import('./machine-pipelines.js').Looked} Looked */
/** @typedef {import('./machine-pipelines-form.js').PipelineForm} PipelineForm */
/** @typedef {import('./machine-form-desk.js').Unheard} Unheard */

/** Why there is nothing to show. @typedef {import('./machine-with-code.js').Locked | import('./machine-pipelines.js').NotShown} Closed */

/** What was heard of a machine; `null` when nobody waits for that any more. @typedef {import('./machine-pipelines.js').PipelinesAnswer | { kind: 'closed', why: Closed } | { kind: 'unheard', why: Unheard } | null} Heard */

/**
 * What the machine says of the draft. `looked` is the last it said, `isCurrent` whether that is of the draft as
 * it is typed, and `why` why it says nothing of it.
 * @typedef {{ looked: Looked | null, isCurrent: boolean, why: Unheard | Closed | null }} Look
 */

/** The description whose drafts are looked at, until `signal`. @typedef {{ name: string, signal: AbortSignal }} Of */

/**
 * What is kept of its drafts: the key of the one the machine was asked about last, what it said of the one it
 * answered last, and the last it could read.
 * @typedef {Of & { asked: string | null, heard: { key: string, draft: string, looked: Looked | null, why: Look['why'] } | null, looked: Looked | null }} Looking
 */

/** How long a person stops typing before the machine is asked what the draft would be, in milliseconds. */
const PAUSE_MS = 600;

/** Whether a machine says nothing because it has to be asked with another code. @param {Look['why']} why */
export const needsCode = (why) => why === 'not_opened' || why === 'no_code';

/** The draft of a form, and all that an answer about it depends on, each as one text. @param {PipelineForm} form */
const keysOf = ({ standing, typed }) => {
  const draft = JSON.stringify(wantedOf({ typed }));
  return { draft, key: JSON.stringify([draft, supposedOf(typed), standing.digest]) };
};

/**
 * @template H
 * @param {{
 *   hear: (listener: string, wants: Readonly<Record<string, unknown>>, signal: AbortSignal) => Promise<Heard>,
 *   formIn: (listener: string) => PipelineForm | null,
 *   asking: Pick<ReturnType<typeof import('./machine-with-code.js').askingWithCode>, 'stopOf' | 'enter' | 'learn'>,
 *   codes: import('./machine-codes.js').MachineCodes,
 *   timer: import('./coalesce.js').Timer<H>,
 *   onChange: () => void,
 * }} deps `hear` asks a machine, and `formIn` is the form that is open for it, `null` while that is on its way
 */
export function draftLooks({ hear, formIn, asking: { stopOf, enter, learn }, codes, timer, onChange }) {
  /** What is looked at, by the checkout. @type {Map<string, Looking>} */
  const looking = new Map();

  /** @param {string} listener @param {Looking} of @param {Partial<Looking>} what */
  const set = (listener, of, what) => {
    const now = looking.get(listener);
    if (now?.signal === of.signal) {
      looking.set(listener, { ...now, ...what });
      onChange();
    }
  };

  /**
   * Keeps what an answer tells of the code. One that opened nothing is asked with no more before the person types
   * another: drafts are looked at while they type elsewhere, and the field of a code takes the focus from there
   * each time the code is refused.
   * @param {string} listener
   * @param {string | null} why
   */
  const learnOf = (listener, why) => {
    if (why === 'not_opened') {
      codes.set(listener, codes.of(listener).opens ? NO_CODE : { signs: null, refused: { why } });
    } else {
      learn(listener, why);
    }
  };

  /** Asks what the draft would be, as it is typed by now. @param {string} listener @param {Looking} of */
  const look = async (listener, of) => {
    const now = formIn(listener);
    if (now === null) {
      // The form is being saved. If it stays open after that, its draft is still to be looked at.
      set(listener, of, { asked: null });
      return;
    }
    const { draft, key } = keysOf(now);
    const answer = await hear(listener, { want: 'look', name: of.name, draft: wantedOf(now), supposed: supposedOf(now.typed) }, of.signal);
    // One that the person typed on from is of no draft any more.
    if (answer === null || looking.get(listener)?.asked !== key) {
      return;
    }
    if (answer.kind !== 'unheard') {
      learnOf(listener, answer.kind === 'closed' ? answer.why : null);
    }
    if (answer.kind === 'looked') {
      set(listener, of, { heard: { key, draft, looked: answer.looked, why: null }, looked: answer.looked });
    } else {
      set(listener, of, { heard: { key, draft, looked: null, why: answer.kind === 'closed' || answer.kind === 'unheard' ? answer.why : 'unread' } });
    }
  };

  /** Has the machine read the draft once the person stops typing, where it is another than it was asked about. @param {string} listener @param {number} [pause] */
  const follow = (listener, pause = PAUSE_MS) => {
    const of = looking.get(listener);
    const now = formIn(listener);
    if (of === undefined || now === null) {
      return;
    }
    const { key } = keysOf(now);
    // The code is typed elsewhere too, as where the form asks for it to find out whether it was saved.
    const hasCodeNow = needsCode(of.heard?.why ?? null) && stopOf(listener) === null;
    if (of.asked === key && !hasCodeNow) {
      return;
    }
    set(listener, of, { asked: key, heard: hasCodeNow ? null : of.heard });
    timer.set(() => {
      if (looking.get(listener)?.asked === key) {
        look(listener, of).catch((error) => console.error('yw: a draft could not be looked at', error));
      }
    }, pause);
  };

  return {
    follow,

    /** Begins with the drafts of a description. @param {string} listener @param {Of} of */
    begin(listener, of) {
      looking.set(listener, { ...of, asked: null, heard: null, looked: null });
    },

    /** @param {string} listener */
    end(listener) {
      looking.delete(listener);
    },

    /** @param {string} listener @returns {Look} */
    of(listener) {
      const { heard = null, looked = null } = looking.get(listener) ?? {};
      const now = formIn(listener);
      return { looked, isCurrent: heard !== null && heard.looked !== null && now !== null && keysOf(now).key === heard.key, why: heard?.why ?? null };
    },

    /** What the draft is, as far as that is known: also that one nobody changed is what stands. @param {string} listener @returns {Pick<Looked, 'text' | 'reads'> | null} */
    draftOf(listener) {
      const now = formIn(listener);
      if (now === null) {
        return null;
      }
      if (asksNothing(now)) {
        return now.standing;
      }
      const heard = looking.get(listener)?.heard ?? null;
      return heard?.draft === keysOf(now).draft ? heard.looked : null;
    },

    /** Asks once more what the draft would be, with the code that is typed where the machine needs one. @param {string} listener */
    again(listener) {
      const of = looking.get(listener);
      if (of !== undefined && (stopOf(listener) === null || enter(listener))) {
        set(listener, of, { asked: null, heard: null });
        follow(listener, 0);
      }
    },
  };
}
