// @ts-check
/**
 * Where a person reads and changes the pipelines of their machines, with the code of each: which there are, and
 * one of them in a form. While that form is open the machine reads every draft of it, so what is shown of a draft,
 * and what becomes of it once it is saved, come of one reading.
 */

import { machineCodes } from './machine-codes.js';
import { unheardOf } from './machine-form-desk.js';
import { asksNothing, copied, formOf, movedTo, seenAs, stopOf, wantedOf, withStopSeen, withText } from './machine-pipelines-form.js';
import { draftLooks } from './machine-pipelines-looks.js';
import { FAULTS } from './machine-pipelines-words.js';
import { parseDescriptionAnswer, parsePipelinesAnswer } from './machine-pipelines.js';
import { sealedDesk } from './machine-sealed-desk.js';
import { askingWithCode } from './machine-with-code.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./machine-pipelines.js').Standing} Standing */
/** @typedef {import('./machine-pipelines.js').Refusal} Refusal */
/** @typedef {import('./machine-pipelines-form.js').Typed} Typed */
/** @typedef {import('./machine-pipelines-form.js').PipelineForm} PipelineForm */
/** @typedef {import('./machine-form-desk.js').Unheard} Unheard */

/** @typedef {import('./machine-pipelines-looks.js').Closed} Closed */
/** @typedef {import('./machine-pipelines-looks.js').Look} Look */
/** @typedef {import('./machine-form-desk.js').Card<PipelineForm, Closed, Refusal>} FormCard */

/**
 * What a card is at: the machine is asked which pipelines there are, it told nothing, they are shown, or one of
 * them is open. `saved` is the one that was saved last. `taking` is what is to take the place of the words in the
 * form once it is read: a version by its number, or a pipeline to copy by its name; `untaken` is one that could not
 * be read.
 * @typedef {{ kind: 'reading' }
 *   | { kind: 'unheard', why: Unheard }
 *   | { kind: 'closed', why: Closed }
 *   | { kind: 'listed', pipelines: readonly import('./machine-pipelines.js').Listed[], saved: string | null }
 *   | { kind: 'open', name: string, card: FormCard, look: Look, taking: number | string | null, untaken: number | string | null }} Card
 */

/** What is kept of a description that is open. @typedef {{ name: string, asking: AbortController, taking: number | string | null, untaken: number | string | null }} Chosen */

/** @type {import('./machine-sealed-desk.js').SealedRules<Standing, Typed, Closed, Refusal, Refusal>} */
const RULES = Object.freeze({
  formOf,
  wantedOf,
  asksNothing,
  stopOf: (form) => {
    const stop = stopOf(form);
    return stop === null ? null : { place: stop.place, why: FAULTS[stop.field] };
  },
  movedTo,
  hasRest: () => false,
  refused: (_, refusal) => refusal,
});

/** @typedef {ReturnType<typeof pipelinesDesk>} PipelinesDesk */

/**
 * @template H
 * @param {Omit<import('./machine-sealed-desk.js').SealedDeskDeps<H>, 'codes'> & { codes?: import('./machine-codes.js').MachineCodes }} deps
 */
export function pipelinesDesk({ codes = machineCodes(), ...kept }) {
  const { onChange, onSignedOut, timer } = kept;
  const withCode = askingWithCode({ ...kept, codes, about: 'pipelines', parse: parsePipelinesAnswer });
  const { stopOf: codeLacks, enter, learn, leave, ask, code, typeCode } = withCode;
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

  const looks = draftLooks({ hear, formIn, asking: withCode, codes, timer, onChange });

  /** Asks nothing more for the description that is open. @param {string} listener */
  const forget = (listener) => {
    chosen.get(listener)?.asking.abort();
    chosen.delete(listener);
    looks.end(listener);
  };

  /** Goes back once a description was saved, or asks about what the form says now. @param {string} listener @param {string} name */
  const afterSave = async (listener, name) => {
    const open = opened.get(listener);
    if (open === undefined || form.cardOf(listener) !== null) {
      looks.follow(listener, 0);
      return;
    }
    const isSaved = form.isSaved(listener);
    forget(listener);
    form.unsay(listener);
    onChange();
    if (isSaved) {
      await list(listener, open.asking.signal, name);
    }
  };

  /** What is on its way into a form, by what asks for it. @type {Map<AbortController, Promise<void>>} */
  const arriving = new Map();

  /**
   * Puts a description that is read from the machine in place of what the form says. Nothing is typed meanwhile,
   * for it would be lost, and the form is saved only once that is there.
   * @param {string} listener
   * @param {Chosen} of
   * @param {{ taking: number | string, which: Readonly<Record<string, unknown>>, put: (standing: Standing) => (typed: Typed) => Typed }} what
   */
  const bring = async (listener, of, { taking, which, put }) => {
    const read = async () => {
      const answer = await hear(listener, { want: 'read', ...which }, of.asking.signal);
      const standing = answer?.kind === 'stands' ? answer.standing : null;
      setChosen(listener, of, { taking: null, untaken: standing === null ? taking : null });
      if (standing !== null) {
        form.type(listener, put(standing));
      }
    };
    setChosen(listener, of, { taking, untaken: null });
    const done = read();
    arriving.set(of.asking, done);
    try {
      await done;
    } finally {
      arriving.delete(of.asking);
    }
  };

  /** Whether the form holds all that was to come into it, once that is known. @param {string} listener */
  const hasAllOfIt = async (listener) => {
    const of = chosen.get(listener);
    if (of === undefined) {
      return false;
    }
    const coming = arriving.get(of.asking);
    await coming;
    const now = chosen.get(listener);
    return now?.asking === of.asking && now.taking === null && (coming === undefined || now.untaken === null);
  };

  /** Goes on once the machine told how a description stands: with what the form is to be a copy of, and a look at it. @param {string} listener @param {Chosen} of */
  const goOn = async (listener, of) => {
    const now = chosen.get(listener);
    if (now?.asking === of.asking && typeof now.taking === 'string' && !arriving.has(of.asking) && formIn(listener) !== null) {
      const { taking } = now;
      await bring(listener, of, { taking, which: { name: taking }, put: (standing) => () => copied(standing) });
    }
    looks.follow(listener, 0);
  };

  /** @param {string} listener @param {(typed: Typed) => Typed} change */
  const type = (listener, change) => {
    if (chosen.get(listener)?.taking === null) {
      form.type(listener, change);
      looks.follow(listener);
    }
  };

  return {
    /** What is open, in the order it was opened. @returns {readonly { machine: Machine, card: Card }[]} */
    opened: () => [...opened.values()].map(({ machine, card }) => {
      const { listener } = machine;
      const of = chosen.get(listener);
      const open = form.cardOf(listener);
      return { machine, card: of === undefined || open === null ? card : { kind: 'open', name: of.name, card: open, look: looks.of(listener), taking: of.taking, untaken: of.untaken } };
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
      const of = { name, asking: new AbortController(), taking: copyOf, untaken: null };
      if (open.card.kind === 'listed') {
        opened.set(listener, { ...open, card: { ...open.card, saved: null } });
      }
      chosen.set(listener, of);
      looks.begin(listener, { name, signal: of.asking.signal });
      await form.open(open.machine);
      await goOn(listener, of);
    },

    /** Asks a machine again, with the code that is typed where it needs one. @param {string} listener */
    async again(listener) {
      const of = chosen.get(listener);
      if (of !== undefined) {
        await form.again(listener);
        await goOn(listener, of);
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
        forget(listener);
        form.close(listener);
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
      const draft = looks.draftOf(listener);
      type(listener, (typed) => seenAs(typed, view, draft) ?? typed);
    },

    /** Whether the draft can be shown so now. @param {string} listener @param {import('./machine-pipelines-form.js').View} view */
    canSee(listener, view) {
      const now = formIn(listener);
      return now !== null && seenAs(now.typed, view, looks.draftOf(listener)) !== null;
    },

    lookAgain: looks.again,

    /** Puts the text of an earlier version in place of the draft. @param {string} listener @param {number} version */
    async take(listener, version) {
      const of = chosen.get(listener);
      if (of === undefined || of.taking !== null) {
        return;
      }
      await bring(listener, of, { taking: version, which: { name: of.name, version }, put: (standing) => (typed) => withText(typed, standing.text) });
      looks.follow(listener);
    },

    /** Saves the description, or brings the field into sight that keeps it from being saved. @param {string} listener */
    async save(listener) {
      if (!await hasAllOfIt(listener)) {
        return;
      }
      const name = chosen.get(listener)?.name ?? '';
      form.type(listener, withStopSeen);
      await form.save(listener);
      await afterSave(listener, name);
    },

    saveAnyway: form.saveAnyway,

    code,

    typeCode,

    /** Asks nothing more. */
    stop() {
      for (const listener of [...chosen.keys()]) {
        forget(listener);
      }
      for (const open of opened.values()) {
        open.asking.abort();
      }
      opened.clear();
      form.stop();
    },
  };
}
