// @ts-check
/**
 * The new labels a form waits for: the project was asked to keep them from the form, and each is chosen in
 * it once the project has it. The form goes on waiting when it is closed and opened again meanwhile. One
 * that was refused leaves the form, so it is not chosen by itself when somebody makes it later. A page that
 * went before the answer came hears of no refusal: the next one chooses what the project has by then.
 */

import { isOnItsWay } from './kanban-form-sending.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-store.js').Kanban} Kanban */
/** @typedef {import('./kanban-filled.js').Entries} Entries */

/** The field of a form that names a label it waits for. */
const AWAITED = 'new-label';

/** Why a label was not made, where its name does not stand beside it. @param {string} name @param {string} why */
export const notMade = (name, why) => tr('Label “{name}”: {why}', { name, why });

/** Whether the project is being asked for a label of this name. @param {Kanban} kanban @param {string} name */
const isBeingMade = (kanban, name) => isOnItsWay({ kanban, ask: 'make-label', subject: null, pick: name });

/**
 * Whether a form waits for a label that is being made.
 * @param {Kanban} kanban
 * @param {Entries} entries what the form holds
 */
export const awaitsLabel = (kanban, entries) => entries.some(([field, name]) => field === AWAITED && isBeingMade(kanban, name));

/**
 * What a form holds once it does not wait for a label any more.
 * @param {Entries} entries
 * @param {string} name
 * @returns {Entries}
 */
export const withoutAwaited = (entries, name) => entries.filter(([field, value]) => field !== AWAITED || value !== name);

/**
 * The labels a form waited for when it was closed that the project has by now. One that this page heard
 * refused is not among them, as the form names it no more.
 * @param {Kanban} kanban
 * @param {import('./kanban-filled.js').Filled} kept what the form held
 * @param {readonly import('./kanban-labels.js').Label[]} labels those of the project
 */
export const madeMeanwhile = (kanban, kept, labels) => kept.all(AWAITED)
  .filter((name) => !isBeingMade(kanban, name) && labels.some((label) => label.name === name));

/**
 * Follows the labels a form waits for until each is made or refused.
 * @param {object} given
 * @param {Kanban} given.kanban
 * @param {import('./kanban-filled.js').Filled} given.kept what the form held when it was opened
 * @param {(name: string) => void} given.onMade
 */
export function useAwaitedLabels({ kanban, kept, onMade }) {
  const [awaited, setAwaited] = useState(() => kept.all(AWAITED).filter((name) => isBeingMade(kanban, name)));
  // Of these no field says any more how they end: the form that asked for them is gone.
  const [inherited] = useState(awaited);
  const [missed, setMissed] = useState(/** @type {readonly string[]} */ ([]));
  const stands = useRef(true);
  const answered = awaited.filter((name) => !isBeingMade(kanban, name));
  const miss = (/** @type {string} */ words) => setMissed((now) => [...now, words]);
  useLayoutEffect(() => () => {
    stands.current = false;
  }, []);
  useLayoutEffect(() => {
    if (answered.length === 0) {
      return;
    }
    setAwaited((now) => now.filter((name) => !answered.includes(name)));
    for (const name of answered) {
      const { refusal } = kanban.progress('make-label', null, name);
      if (refusal === null) {
        onMade(name);
      } else if (inherited.includes(name)) {
        miss(notMade(name, refusal.why));
      }
    }
  });
  return {
    awaited,
    fields: awaited.map((name) => h('input', { key: `awaited ${name}`, type: 'hidden', name: AWAITED, value: name })),
    /** Why those that were not made were not. */
    why: missed.join(' '),
    isBusy: (/** @type {string} */ name) => isBeingMade(kanban, name),
    /** Waits for one more. @param {string} name */
    follow(name) {
      setMissed([]);
      setAwaited((now) => [...now, name]);
    },
    /** Says it in the form, or on the board once the form is gone. @param {string} words */
    say: (words) => (stands.current ? miss(words) : kanban.say(words)),
  };
}
