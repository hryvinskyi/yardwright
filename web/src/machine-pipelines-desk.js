// @ts-check
/**
 * Where a person reads and changes the pipelines of their machines, with the code of each: which there are, and
 * one of them in a form. While that form is open the machine reads every draft of it, so what is shown of a draft,
 * and what becomes of it once it is saved, come of one reading.
 */

import { machineCodes } from './machine-codes.js';
import { unheardOf } from './machine-form-desk.js';
import { asksNothing, copied, formOf, movedTo, seenAs, stopOf, supposedOf, wantedOf, withText } from './machine-pipelines-form.js';
import { faultSaid } from './machine-pipelines-words.js';
import { parseDescriptionAnswer, parsePipelinesAnswer } from './machine-pipelines.js';
import { sealedDesk } from './machine-sealed-desk.js';
import { askingWithCode } from './machine-with-code.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./machine-pipelines.js').Standing} Standing */
/** @typedef {import('./machine-pipelines.js').Looked} Looked */
/** @typedef {import('./machine-pipelines.js').Refusal} Refusal */
/** @typedef {import('./machine-pipelines-form.js').Typed} Typed */
/** @typedef {import('./machine-pipelines-form.js').PipelineForm} PipelineForm */
/** @typedef {import('./machine-form-desk.js').Unheard} Unheard */

/** Why there is nothing to show. @typedef {import('./machine-with-code.js').Locked | import('./machine-pipelines.js').NotShown} Closed */

/** @typedef {import('./machine-form-desk.js').Card<PipelineForm, Closed, Refusal>} FormCard */

/**
 * What the machine says of the draft. `looked` is the last it said, `isCurrent` whether that is of the draft as
 * it is typed, and `why` why it says nothing of it.
 * @typedef {{ looked: Looked | null, isCurrent: boolean, why: Unheard | Closed | null }} Look
 */

/**
 * What a card is at: the machine is asked which pipelines there are, it told nothing, they are shown, or one of
 * them is open. `saved` is the one that was saved last, `taking` the version that is read, and `untaken` one that
 * could not be, or the name of a pipeline that could not be copied.
 * @typedef {{ kind: 'reading' }
 *   | { kind: 'unheard', why: Unheard }
 *   | { kind: 'closed', why: Closed }
 *   | { kind: 'listed', pipelines: readonly import('./machine-pipelines.js').Listed[], saved: string | null }
 *   | { kind: 'open', name: string, card: FormCard, look: Look, taking: number | null, untaken: number | string | null }} Card
 */

/** What is kept of a description that is open. @typedef {{ name: string, asking: AbortController, asked: string | null, heard: { key: string, draft: string, looked: Looked | null, why: Look['why'] } | null, looked: Looked | null, taking: number | null, untaken: number | string | null }} Chosen */

/** How long a person stops typing before the machine is asked what the draft would be, in milliseconds. */
const PAUSE_MS = 600;

/** @type {import('./machine-sealed-desk.js').SealedRules<Standing, Typed, Closed, Refusal, Refusal>} */
const RULES = Object.freeze({
  formOf,
  wantedOf,
  asksNothing,
  stopOf: (form) => {
    const stop = stopOf(form);
    return stop === null ? null : { place: stop.place, why: faultSaid(stop.field) };
  },
  movedTo,
  hasRest: () => false,
  refused: (_, refusal) => refusal,
});

/** The draft of a form, and all that an answer about it depends on, each as one text. @param {PipelineForm} form */
const keysOf = ({ standing, typed }) => {
  const draft = JSON.stringify(wantedOf({ typed }));
  return { draft, key: JSON.stringify([draft, supposedOf(typed), standing.digest]) };
};

/** @typedef {ReturnType<typeof pipelinesDesk>} PipelinesDesk */

/**
 * @template H
 * @param {Omit<import('./machine-sealed-desk.js').SealedDeskDeps<H>, 'codes'> & { codes?: import('./machine-codes.js').MachineCodes }} deps
 */
export function pipelinesDesk({ codes = machineCodes(), ...kept }) {
  const { onChange, onSignedOut, timer } = kept;
  const { stopOf: codeLacks, enter, learn, leave, ask, code, typeCode } = askingWithCode({ ...kept, codes, about: 'pipelines', parse: parsePipelinesAnswer });
  /** What is open, by the checkout. @type {Map<string, { machine: Machine, card: Exclude<Card, { kind: 'open' }>, asking: AbortController }>} */
  const opened = new Map();
  /** The description that is open there. @type {Map<string, Chosen>} */
  const chosen = new Map();
  const form = sealedDesk({
    ...kept,
    codes,
    about: 'pipelines',
    parse: parseDescriptionAnswer,
    rules: RULES,
    beside: (listener) => ({ name: chosen.get(listener)?.name }),
  });

  /** @param {string} listener @param {Exclude<Card, { kind: 'open' }>} card */
  const set = (listener, card) => {
    const open = opened.get(listener);
    if (open !== undefined) {
      opened.set(listener, { ...open, card });
      onChange();
    }
  };

  /** @param {string} listener @param {Chosen} of @param {Partial<Chosen>} what */
  const setChosen = (listener, of, what) => {
    if (chosen.get(listener)?.asking === of.asking) {
      chosen.set(listener, { ...(chosen.get(listener) ?? of), ...what });
      onChange();
    }
  };

  /**
   * Asks a machine about its pipelines; `null` when nobody waits for that any more.
   * @param {string} listener
   * @param {Readonly<Record<string, unknown>>} wants
   * @param {AbortSignal} signal
   */
  const hear = async (listener, wants, signal) => {
    const heard = await ask(listener, wants, signal);
    if (heard.kind === 'given-up' || signal.aborted) {
      return null;
    }
    if (heard.kind === 'signed-out') {
      onSignedOut();
    }
    return heard.kind === 'answered' ? heard.answer : { kind: /** @type {const} */ ('unheard'), why: unheardOf(heard) };
  };

  /** Asks which pipelines there are. @param {string} listener @param {AbortSignal} signal @param {string | null} saved */
  const list = async (listener, signal, saved) => {
    const answer = await hear(listener, { want: 'read' }, signal);
    if (answer === null) {
      return;
    }
    if (answer.kind !== 'unheard') {
      learn(listener, answer.kind === 'closed' ? answer.why : null);
    }
    if (answer.kind === 'listed') {
      set(listener, { kind: 'listed', pipelines: answer.pipelines, saved });
    } else {
      set(listener, answer.kind === 'closed' || answer.kind === 'unheard' ? answer : { kind: 'closed', why: 'unread' });
    }
  };

  /** The form that is open, and nothing while it is on its way. @param {string} listener */
  const formIn = (listener) => {
    const card = form.cardOf(listener);
    return card?.kind === 'form' && card.busy === null ? card.form : null;
  };

  /** Asks what the draft would be, as it is typed by now. @param {string} listener @param {Chosen} of */
  const look = async (listener, of) => {
    const now = formIn(listener);
    if (now === null || of.asking.signal.aborted) {
      return;
    }
    const { draft, key } = keysOf(now);
    const answer = await hear(listener, { want: 'look', name: of.name, draft: wantedOf(now), supposed: supposedOf(now.typed) }, of.asking.signal);
    // One that the person typed on from is of no draft any more.
    if (answer === null || chosen.get(listener)?.asked !== key) {
      return;
    }
    if (answer.kind === 'looked') {
      setChosen(listener, of, { heard: { key, draft, looked: answer.looked, why: null }, looked: answer.looked });
    } else {
      setChosen(listener, of, { heard: { key, draft, looked: null, why: answer.kind === 'closed' || answer.kind === 'unheard' ? answer.why : 'unread' } });
    }
  };

  /** Has the machine read the draft once the person stops typing, where it is another than it was asked about. @param {string} listener @param {number} [pause] */
  const follow = (listener, pause = PAUSE_MS) => {
    const of = chosen.get(listener);
    const now = formIn(listener);
    if (of === undefined || now === null) {
      return;
    }
    const { key } = keysOf(now);
    if (of.asked === key) {
      return;
    }
    setChosen(listener, of, { asked: key });
    timer.set(() => {
      if (chosen.get(listener)?.asked === key) {
        look(listener, of).catch((error) => console.error('yw: a draft could not be looked at', error));
      }
    }, pause);
  };

  /** @param {string} listener @returns {Look} */
  const lookOf = (listener) => {
    const { heard = null, looked = null } = chosen.get(listener) ?? {};
    const now = formIn(listener);
    return { looked, isCurrent: heard !== null && heard.looked !== null && now !== null && keysOf(now).key === heard.key, why: heard?.why ?? null };
  };

  /** What the draft is, as far as that is known: also that one nobody changed is what stands. @param {string} listener @returns {Pick<Looked, 'text' | 'reads'> | null} */
  const draftOf = (listener) => {
    const now = formIn(listener);
    if (now === null) {
      return null;
    }
    if (asksNothing(now)) {
      return now.standing;
    }
    const heard = chosen.get(listener)?.heard ?? null;
    return heard?.draft === keysOf(now).draft ? heard.looked : null;
  };

  /** Goes back from a description to all of them. @param {string} listener */
  const leaveForm = (listener) => {
    chosen.get(listener)?.asking.abort();
    chosen.delete(listener);
    form.close(listener);
  };

  /** Goes back once a description was saved, or asks about what the form says now. @param {string} listener @param {string} name */
  const afterSave = async (listener, name) => {
    const open = opened.get(listener);
    if (open === undefined || form.cardOf(listener) !== null) {
      follow(listener, 0);
      return;
    }
    const isSaved = form.isSaved(listener);
    chosen.get(listener)?.asking.abort();
    chosen.delete(listener);
    form.unsay(listener);
    onChange();
    if (isSaved) {
      await list(listener, open.asking.signal, name);
    }
  };

  /** What is on its way into the form of a machine. @type {Map<string, Promise<void>>} */
  const arriving = new Map();

  /** Brings something into the form, which is saved only once that is there. @param {string} listener @param {() => Promise<void>} act */
  const bring = async (listener, act) => {
    const done = act();
    arriving.set(listener, done);
    try {
      await done;
    } finally {
      arriving.delete(listener);
    }
  };

  /** Whether the form holds all that was to come into it, once that is known. @param {string} listener */
  const hasAllOfIt = async (listener) => {
    const coming = arriving.get(listener);
    await coming;
    return coming === undefined || chosen.get(listener)?.untaken === null;
  };

  /** Reads a description that is not the one in the form. @param {string} listener @param {Chosen} of @param {Readonly<Record<string, unknown>>} which */
  const readOther = async (listener, of, which) => {
    const answer = await hear(listener, { want: 'read', ...which }, of.asking.signal);
    return answer?.kind === 'stands' ? answer.standing : null;
  };

  /** @param {string} listener @param {(typed: Typed) => Typed} change */
  const type = (listener, change) => {
    form.type(listener, change);
    follow(listener);
  };

  return {
    /** What is open, in the order it was opened. @returns {readonly { machine: Machine, card: Card }[]} */
    opened: () => [...opened.values()].map(({ machine, card }) => {
      const { listener } = machine;
      const of = chosen.get(listener);
      const open = form.cardOf(listener);
      return { machine, card: of === undefined || open === null ? card : { kind: 'open', name: of.name, card: open, look: lookOf(listener), taking: of.taking, untaken: of.untaken } };
    }),

    /** Shows the pipelines of a machine, or what the person has to do first. @param {Machine} machine */
    async open(machine) {
      const { listener } = machine;
      if (opened.has(listener)) {
        return;
      }
      const why = codeLacks(listener);
      const asking = new AbortController();
      opened.set(listener, { machine, card: why === null ? { kind: 'reading' } : { kind: 'closed', why }, asking });
      onChange();
      if (why === null) {
        await list(listener, asking.signal, null);
      }
    },

    /**
     * Opens one of them, or the form of a new one.
     * @param {string} listener
     * @param {string} name
     * @param {string | null} [copyOf] the one that a new one begins as
     */
    async choose(listener, name, copyOf = null) {
      const open = opened.get(listener);
      if (open === undefined || chosen.has(listener)) {
        return;
      }
      /** @type {Chosen} */
      const of = { name, asking: new AbortController(), asked: null, heard: null, looked: null, taking: null, untaken: null };
      if (open.card.kind === 'listed') {
        opened.set(listener, { ...open, card: { ...open.card, saved: null } });
      }
      chosen.set(listener, of);
      await form.open(open.machine);
      if (copyOf !== null && formIn(listener) !== null) {
        await bring(listener, async () => {
          const begins = await readOther(listener, of, { name: copyOf });
          if (begins === null) {
            setChosen(listener, of, { untaken: copyOf });
          } else {
            form.type(listener, () => copied(begins));
          }
        });
      }
      follow(listener, 0);
    },

    /** Asks a machine again, with the code that is typed where it needs one. @param {string} listener */
    async again(listener) {
      if (chosen.has(listener)) {
        await form.again(listener);
        follow(listener, 0);
        return;
      }
      const open = opened.get(listener);
      if (open !== undefined && (open.card.kind === 'closed' || open.card.kind === 'unheard') && (codeLacks(listener) === null || enter(listener))) {
        set(listener, { kind: 'reading' });
        await list(listener, open.asking.signal, null);
      }
    },

    /** Goes back to the pipelines, or from these to the machine. @param {string} listener */
    close(listener) {
      if (chosen.has(listener)) {
        leaveForm(listener);
        return;
      }
      leave(listener);
      opened.get(listener)?.asking.abort();
      opened.delete(listener);
      onChange();
    },

    type,

    /** Shows a description in another way, where the draft can be shown so. @param {string} listener @param {import('./machine-pipelines-form.js').View} view */
    see(listener, view) {
      const draft = draftOf(listener);
      type(listener, (typed) => seenAs(typed, view, draft) ?? typed);
    },

    /** Whether the draft can be shown so now. @param {string} listener @param {import('./machine-pipelines-form.js').View} view */
    canSee(listener, view) {
      const now = formIn(listener);
      return now !== null && seenAs(now.typed, view, draftOf(listener)) !== null;
    },

    /** Asks once more what the draft would be. @param {string} listener */
    lookAgain(listener) {
      const of = chosen.get(listener);
      if (of !== undefined) {
        setChosen(listener, of, { asked: null, heard: null });
        follow(listener, 0);
      }
    },

    /** Puts the text of an earlier version in place of the draft. @param {string} listener @param {number} version */
    async take(listener, version) {
      const of = chosen.get(listener);
      if (of === undefined || of.taking !== null) {
        return;
      }
      setChosen(listener, of, { taking: version, untaken: null });
      await bring(listener, async () => {
        const standing = await readOther(listener, of, { name: of.name, version });
        setChosen(listener, of, { taking: null, untaken: standing === null ? version : null });
        if (standing !== null) {
          type(listener, (typed) => withText(typed, standing.text));
        }
      });
    },

    /** @param {string} listener */
    async save(listener) {
      if (!await hasAllOfIt(listener)) {
        return;
      }
      const name = chosen.get(listener)?.name ?? '';
      await form.save(listener);
      await afterSave(listener, name);
    },

    saveAnyway: form.saveAnyway,

    code,

    typeCode,

    /** Asks nothing more. */
    stop() {
      for (const { asking } of [...opened.values(), ...chosen.values()]) {
        asking.abort();
      }
      opened.clear();
      chosen.clear();
      form.stop();
    },
  };
}
