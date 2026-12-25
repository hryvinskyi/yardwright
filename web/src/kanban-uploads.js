// @ts-check
/**
 * The files on their way to the server. Those chosen for an item go at once, one by one. Those of a
 * comment wait for it, go before it and are named by it, so the comment shows with all of them or not
 * at all; those of a new item go once it is created. What did not arrive stays chosen with the reason
 * and goes under the same key again, so a repeat never attaches a file twice.
 */

import { MOST_ON_NOTE, NOTHING_CHOSEN, pastedFiles, withPicked } from './kanban-attaching.js';
import { id as parseId, record } from './shape.js';

/** @typedef {import('./kanban-attaching.js').Choice} Choice */
/** @typedef {import('./kanban-attaching.js').Chosen} Chosen */
/** @typedef {import('./kanban-attaching.js').Picked} Picked */
/** @typedef {import('./kanban-requests.js').Ask} Ask */

/** What a person reads of a file whose sending got no answer. */
const UNANSWERED = 'No answer came. Send it again.';

/**
 * What a place shows of its files, and what can be done with them.
 * @typedef {object} Attaching
 * @property {Choice} choice
 * @property {boolean} going whether they are on their way, or the form they belong to is
 * @property {boolean} locked whether none can be added or taken away now
 * @property {(picked: readonly Picked[]) => void} add
 * @property {(pasted: import('./kanban-attaching.js').Pasted) => boolean} paste adds the files a paste
 *   brings; answers whether it brings any, else it means its text
 * @property {(key: string) => void} take takes a file out of what was chosen
 * @property {() => void} again sends what did not arrive
 */

/**
 * The files of a form: which one, and the name its text is kept under.
 * @typedef {{ ask: Ask, item: number | null, key: string }} OfForm
 */

/**
 * @typedef {object} UploadsDeps
 * @property {import('./kanban-gateway.js').KanbanGateway['upload']} upload
 * @property {(item: number, file: number) => Promise<import('./kanban-gateway.js').ChangeOutcome>} discard takes a file
 *   off the server that still waits for its comment; one a comment has stays
 * @property {() => string} newKey
 * @property {() => Date} now
 * @property {() => Promise<void>} readBack
 * @property {(item: number) => string} nameOf
 * @property {(words: string) => void} say
 * @property {() => void} redraw
 * @property {() => void} onSignedOut
 */

/** The place of the files an item itself gets. @param {number} item */
const ownPlace = (item) => `own ${item}`;

/** `shot.png` or `3 files`. @param {readonly Chosen[]} files */
const counted = (files) => (files.length === 1 ? files[0]?.name ?? '' : `${files.length} files`);

/** @param {readonly Chosen[]} files */
const are = (files) => (files.length === 1 ? 'is' : 'are');

/** @param {UploadsDeps} deps */
export function createUploads({ upload, discard, newKey, now, readBack, nameOf, say, redraw, onSignedOut }) {
  /** @type {Map<string, Choice>} */
  const places = new Map();
  /** @type {Set<string>} */
  const going = new Set();
  const stopped = new AbortController();

  /** @param {string} place */
  const at = (place) => places.get(place) ?? NOTHING_CHOSEN;

  /** @param {string} place @param {Choice} choice */
  const put = (place, choice) => {
    if (choice.files.length === 0 && choice.leftOut === '') {
      places.delete(place);
    } else {
      places.set(place, choice);
    }
    redraw();
  };

  /** @param {string} place @param {(one: Chosen) => boolean} keep */
  const only = (place, keep) => put(place, { ...at(place), files: at(place).files.filter(keep) });

  /** @param {string} place @param {(one: Chosen) => boolean} which @param {Partial<Chosen>} change */
  const amend = (place, which, change) => put(place, {
    ...at(place),
    files: at(place).files.map((one) => (which(one) ? { ...one, ...change } : one)),
  });

  /** @param {string} place @param {Chosen['standing']} standing */
  const standing = (place, standing) => at(place).files.filter((one) => one.standing === standing);

  /**
   * Sends one file, and answers how it stands then: `unanswered` when nobody knows whether it arrived.
   * @param {string} place
   * @param {Chosen} one
   * @param {{ item: number, draft: boolean }} to
   * @returns {Promise<'sent' | 'refused' | 'unanswered'>}
   */
  const sendOne = async (place, { key, name, content }, to) => {
    const itself = (/** @type {Chosen} */ other) => other.key === key;
    amend(place, itself, { standing: 'sending', why: '' });
    try {
      const answer = await upload({ ...to, name, key }, content, stopped.signal);
      if (answer.kind === 'ok') {
        amend(place, itself, { standing: 'sent', file: parseId(record(record(answer.body, '$').file, '$.file').id, '$.file.id') });
        return 'sent';
      }
      if (answer.kind === 'refused') {
        amend(place, itself, { standing: 'refused', why: answer.message });
        return 'refused';
      }
      if (answer.kind === 'signed-out') {
        onSignedOut();
      }
      return 'unanswered';
    } finally {
      amend(place, (other) => itself(other) && other.standing === 'sending', { standing: 'refused', why: UNANSWERED });
    }
  };

  /**
   * Sends what waits at a place, one by one, also what is chosen meanwhile. It stops when no answer
   * comes, since the next would wait for one as long; and when a file of a comment is refused, since
   * the comment cannot go without it.
   * @param {string} place
   * @param {{ item: number, draft: boolean }} to
   * @returns {Promise<boolean>} whether it came to the end
   */
  const sendAll = async (place, to) => {
    for (let [one] = standing(place, 'waits'); one !== undefined; [one] = standing(place, 'waits')) {
      const came = await sendOne(place, one, to);
      if (came === 'unanswered' || (to.draft && came === 'refused')) {
        return false;
      }
    }
    return true;
  };

  /** What did not arrive waits to go again. @param {string} place */
  const retry = (place) => amend(place, (one) => one.standing === 'refused', { standing: 'waits', why: '' });

  /**
   * Says how the files of an item went: those that did not arrive by name, since its window may be
   * closed.
   * @param {number} item
   * @param {boolean} quiet whether only what failed is said
   */
  const tell = (item, quiet) => {
    const sent = standing(ownPlace(item), 'sent');
    const failed = standing(ownPlace(item), 'refused');
    const [first] = failed;
    if (first !== undefined) {
      say(`${nameOf(item)}: ${failed.length === 1 ? `${first.name} was not added. ${first.why}` : `${counted(failed)} were not added.`}`);
    } else if (!quiet && sent.length > 0) {
      say(`${counted(sent)} ${are(sent)} added to ${nameOf(item)}.`);
    }
  };

  /**
   * Sends the files of an item. What arrived is shown by the item itself once it was read again; the
   * rest stays with its reason.
   * @param {number} item
   * @param {boolean} quiet
   */
  const attach = async (item, quiet) => {
    const place = ownPlace(item);
    if (going.has(place)) {
      return;
    }
    going.add(place);
    try {
      let goesOn = true;
      while (goesOn && standing(place, 'waits').length > 0) {
        goesOn = await sendAll(place, { item, draft: false });
        tell(item, quiet);
        if (standing(place, 'sent').length > 0) {
          await readBack();
          only(place, (one) => one.standing !== 'sent');
        }
      }
    } finally {
      going.delete(place);
      redraw();
    }
  };

  /** @param {number} item @param {boolean} [quiet] */
  const start = (item, quiet = false) => {
    attach(item, quiet).catch((error) => {
      if (!stopped.signal.aborted) {
        console.error('yw: files could not be sent', error);
      }
    });
  };

  /** @param {unknown} why */
  const notTakenOff = (why) => console.error('yw: a file no comment names stays on the server for a day or two', why);

  /**
   * Takes files off the server that no comment will name. One that stays there is removed by the
   * server itself later, so the person is told nothing of it.
   * @param {number} item
   * @param {readonly Chosen[]} files
   */
  const throwAway = (item, files) => {
    for (const { file } of files) {
      if (file !== null) {
        discard(item, file).then((answer) => {
          if (answer.kind !== 'ok') {
            notTakenOff(answer);
          }
        }).catch(notTakenOff);
      }
    }
  };

  /**
   * The ways files come to a place.
   * @param {(picked: readonly Picked[]) => void} add
   * @returns {Pick<Attaching, 'add' | 'paste'>}
   */
  const waysIn = (add) => ({
    add,
    paste: (pasted) => {
      const files = pastedFiles(pasted, now());
      if (files.length > 0) {
        add(files);
      }
      return files.length > 0;
    },
  });

  return {
    /** The files an item itself gets. @param {number} item @returns {Attaching} */
    ofItem(item) {
      const place = ownPlace(item);
      return {
        choice: at(place),
        going: going.has(place),
        locked: false,
        ...waysIn((picked) => {
          put(place, withPicked(at(place), picked, { newKey, most: Infinity }));
          start(item);
        }),
        take: (key) => only(place, (one) => one.key !== key),
        again: () => {
          retry(place);
          start(item);
        },
      };
    },

    /**
     * The files of a form, which go when it is sent.
     * @param {OfForm} form
     * @param {boolean} sending whether the form is on its way
     * @returns {Attaching}
     */
    ofForm({ ask, item, key: place }, sending) {
      return {
        choice: at(place),
        going: sending,
        locked: sending,
        ...waysIn((picked) => put(place, withPicked(at(place), picked, { newKey, most: ask === 'note' ? MOST_ON_NOTE : Infinity }))),
        take: (key) => {
          if (item !== null) {
            throwAway(item, at(place).files.filter((one) => one.key === key));
          }
          only(place, (one) => one.key !== key);
        },
        again: () => {},
      };
    },

    /**
     * Has the files of a comment on the server before the comment is sent. Answers the entries that
     * name them, or why it cannot go; the file that did not arrive carries its own reason.
     * @param {OfForm} form
     * @returns {Promise<{ entries: import('./kanban-filled.js').Entries } | { why: string }>}
     */
    async ready({ ask, item, key: place }) {
      if (ask !== 'note' || item === null) {
        return { entries: [] };
      }
      retry(place);
      await sendAll(place, { item, draft: true });
      const { files } = at(place);
      const missing = files.find((one) => one.standing === 'refused') ?? files.find((one) => one.standing !== 'sent');
      return missing === undefined
        ? { entries: files.map(({ file }) => /** @type {const} */ (['file', String(file)])) }
        : { why: `${missing.name} did not reach the server, so nothing is sent.` };
    },

    /**
     * What a form that was made does with its files: those of a comment are its own by now, and those
     * of a new item go to it. Answers what is said of them, after the rest.
     * @param {OfForm} form
     * @param {() => number} created the item a creation made
     * @returns {string}
     */
    made({ ask, key: place }, created) {
      const { files } = at(place);
      put(place, NOTHING_CHOSEN);
      if (ask !== 'new' || files.length === 0) {
        return '';
      }
      const item = created();
      put(ownPlace(item), { files: [...at(ownPlace(item)).files, ...files], leftOut: '' });
      start(item, true);
      return ` ${counted(files)} ${are(files)} being added to it.`;
    },

    /**
     * Has the files sent anew that the server no longer keeps for the comment.
     * @param {OfForm} form
     * @param {readonly number[]} gone their ids
     */
    gone({ key: place }, gone) {
      for (const one of at(place).files.filter(({ file }) => file !== null && gone.includes(file))) {
        amend(place, ({ key }) => key === one.key, { key: newKey(), standing: 'waits', file: null });
      }
    },

    /** Forgets the files of a form that was cancelled. @param {OfForm} form */
    forget({ item, key: place }) {
      if (item !== null) {
        throwAway(item, at(place).files);
      }
      put(place, NOTHING_CHOSEN);
    },

    /** Stops what is on its way. */
    stop() {
      stopped.abort();
    },
  };
}
