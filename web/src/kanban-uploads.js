// @ts-check
/**
 * The files on their way to the server. Those chosen for an item go at once, one by one. Those of a
 * comment, and of words to an agent, wait for them, go before them and are named by them, so the comment
 * shows with all of its files or not at all; those of a new item go once it is created. What did not arrive
 * stays chosen with the reason and goes under the same key again, so a repeat never attaches a file twice.
 */

import { NOTHING_CHOSEN, pastedFiles, withPicked } from './kanban-attaching.js';
import { filesOf, ownWay } from './kanban-form-files.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-attaching.js').Choice} Choice */
/** @typedef {import('./kanban-attaching.js').Chosen} Chosen */
/** @typedef {import('./kanban-attaching.js').Picked} Picked */
/** @typedef {import('./kanban-requests.js').Ask} Ask */
/** @typedef {import('./kanban-form-files.js').Way} Way */

/** What a person reads of a file whose sending got no answer. */
const UNANSWERED = tr('No answer came. Send it again.');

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
 * The files of a form: which one, what was picked with it, and the name its text is kept under.
 * @typedef {{ ask: Ask, item: number | null, pick: string, key: string }} OfForm
 */

/**
 * @typedef {object} UploadsDeps
 * @property {import('./kanban-gateway.js').KanbanGateway['upload']} upload
 * @property {import('./kanban-gateway.js').KanbanGateway['send']} send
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

/** @param {UploadsDeps} deps */
export function createUploads({ upload, send, newKey, now, readBack, nameOf, say, redraw, onSignedOut }) {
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
   * @param {Way} way
   * @returns {Promise<'sent' | 'refused' | 'unanswered'>}
   */
  const sendOne = async (place, { key, name, content }, way) => {
    const itself = (/** @type {Chosen} */ other) => other.key === key;
    amend(place, itself, { standing: 'sending', why: '' });
    try {
      const answer = await upload(way.upload({ key, name }), content, stopped.signal);
      if (answer.kind === 'ok') {
        amend(place, itself, { standing: 'sent', file: way.storedAs(answer.body) });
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
   * comes, since the next would wait for one as long; and when one is refused and `allOrNone` are to go,
   * since a comment cannot go without it.
   * @param {string} place
   * @param {Way} way
   * @param {boolean} allOrNone
   * @returns {Promise<boolean>} whether it came to the end
   */
  const sendAll = async (place, way, allOrNone) => {
    for (let [one] = standing(place, 'waits'); one !== undefined; [one] = standing(place, 'waits')) {
      const came = await sendOne(place, one, way);
      if (came === 'unanswered' || (allOrNone && came === 'refused')) {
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
    const [arrived] = sent;
    const [first] = failed;
    if (first !== undefined) {
      const told = failed.length === 1
        ? `${tr('{name} was not added.', { name: first.name })} ${first.why}`
        : trCount('{count} file was not added.', '{count} files were not added.', failed.length);
      say(`${nameOf(item)}: ${told}`);
    } else if (!quiet && arrived !== undefined) {
      say(sent.length === 1
        ? tr('{name} is added to {item}.', { name: arrived.name, item: nameOf(item) })
        : trCount('{count} file is added to {item}.', '{count} files are added to {item}.', sent.length, { item: nameOf(item) }));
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
        goesOn = await sendAll(place, ownWay(item), false);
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
  const notTakenOff = (why) => console.error('yw: a file that nothing names stays on the server for a day or two', why);

  /** The way of the files that go before a form. @param {OfForm} form */
  const wayOf = (form) => filesOf(form.ask)?.ahead(form) ?? null;

  /**
   * Takes files of a form off the server that nothing will name. The server keeps one that is named
   * already, and removes one that stays there by itself later, so the person is told nothing of it.
   * @param {OfForm} form
   * @param {readonly Chosen[]} files
   */
  const throwAway = (form, files) => {
    const way = wayOf(form);
    for (const { file } of files) {
      if (way !== null && file !== null) {
        send(way.takeBack(file)).then((answer) => {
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
     * @param {number} [beside] how many files the form has that were not chosen in it
     * @returns {Attaching}
     */
    ofForm(form, sending, beside = 0) {
      const { key: place } = form;
      const takes = filesOf(form.ask);
      return {
        choice: at(place),
        going: sending,
        locked: sending,
        ...(takes === null
          ? { add: () => {}, paste: () => false }
          : waysIn((picked) => put(place, withPicked(at(place), picked, { newKey, beside, most: takes.most, flaw: takes.flaw })))),
        take: (key) => {
          throwAway(form, at(place).files.filter((one) => one.key === key));
          only(place, (one) => one.key !== key);
        },
        again: () => {},
      };
    },

    /**
     * Has the files on the server that go before a form. Answers the entries that name them, or why the
     * form cannot go; the file that did not arrive carries its own reason.
     * @param {OfForm} form
     * @returns {Promise<{ entries: import('./kanban-filled.js').Entries } | { why: string }>}
     */
    async ready(form) {
      const { key: place } = form;
      const way = wayOf(form);
      if (way === null) {
        return { entries: [] };
      }
      retry(place);
      await sendAll(place, way, true);
      const { files } = at(place);
      const missing = files.find((one) => one.standing === 'refused') ?? files.find((one) => one.standing !== 'sent');
      return missing === undefined
        ? { entries: files.flatMap(({ file }) => (file === null ? [] : [/** @type {const} */ ([way.field, file])])) }
        : { why: tr('{name} did not reach the server, so nothing is sent.', { name: missing.name }) };
    },

    /**
     * What a form that was made does with its files: those that went before it are its own by now, and
     * those of a new item go to it. Answers what is said of them, after the rest.
     * @param {OfForm} form
     * @param {() => number} created the item a creation made
     * @returns {string}
     */
    made(form, created) {
      const { key: place } = form;
      const { files } = at(place);
      const [first] = files;
      put(place, NOTHING_CHOSEN);
      if (wayOf(form) !== null || first === undefined) {
        return '';
      }
      const item = created();
      put(ownPlace(item), { files: [...at(ownPlace(item)).files, ...files], leftOut: '' });
      start(item, true);
      return ` ${files.length === 1
        ? tr('{name} is being added to it.', { name: first.name })
        : trCount('{count} file is being added to it.', '{count} files are being added to it.', files.length)}`;
    },

    /**
     * Has the files sent anew that the server no longer keeps for a form.
     * @param {OfForm} form
     * @param {readonly string[]} gone the names it knew them by
     * @returns {readonly string[]} those that were not chosen in the form, so that it cannot send them
     */
    gone({ key: place }, gone) {
      const { files } = at(place);
      for (const one of files.filter(({ file }) => file !== null && gone.includes(file))) {
        amend(place, ({ key }) => key === one.key, { key: newKey(), standing: 'waits', file: null });
      }
      return gone.filter((name) => files.every(({ file }) => file !== name));
    },

    /** Forgets the files of a form that was cancelled. @param {OfForm} form */
    forget(form) {
      throwAway(form, at(form.key).files);
      put(form.key, NOTHING_CHOSEN);
    },

    /** Stops what is on its way. */
    stop() {
      stopped.abort();
    },
  };
}
