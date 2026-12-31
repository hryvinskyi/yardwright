// @ts-check
/**
 * What a page knows of its connection to the server. The page follows the work over one stream and asks for
 * everything else in requests of their own, and either works without the other: a proxy that holds streams
 * back lets every request through. So a silent stream alone takes nothing from the page. The server is asked,
 * and only one that does not answer is lost. Whatever it answers later brings the page back, wherever the
 * question came from: the page reads its state again, and only then is it told that it may act. The clock, the
 * timer and the question are parameters, so a test drives it without a page.
 *
 * An open stream proves nothing by itself: a proxy can keep what it brings, and a way that is cut off without a
 * word leaves it open for good. So the page follows the work from the first thing the stream brings, and one that
 * brings nothing for a while is opened anew.
 */

import { oneWait } from './one-wait.js';
import { reconnectDelay } from './reconnect.js';

/** How long something may be wrong before the page says so, in milliseconds. */
export const PATIENCE_MS = 3000;

/**
 * How long the stream may bring nothing, in milliseconds. While nothing happens the server says every 10 seconds
 * that the stream is open (`BROWSER_HEARTBEAT` in its `stream.rs`).
 */
export const SILENCE_MS = 15_000;

/**
 * `live`: the page follows the work, or has not been away long enough to say otherwise. `quiet`: the server
 * answers, but the page stands still: the stream does not open, or the last read of the page's state failed.
 * `lost`: the server does not answer, or the page has not read its state since it did not.
 * @typedef {'live' | 'quiet' | 'lost'} Link
 */

/**
 * How the page stands, and the moment up to which it shows the work as it was.
 * @typedef {{ link: Link, asOf: Date }} Standing
 */

/**
 * @template H
 * @typedef {object} ConnectionPorts
 * @property {() => Promise<boolean>} ask asks the server for anything; whether it answered
 * @property {() => Date} now
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => number} random a number in [0, 1)
 * @property {() => void} onReopen what is left of the stream from before is to be opened anew
 * @property {() => Promise<unknown>} onReread the page is to read its state again
 * @property {(standing: Standing) => void} onChange
 */

/** @typedef {ReturnType<typeof connection>} Connection */

/** The later of two moments. @param {Date} one @param {Date} other */
const later = (one, other) => (other > one ? other : one);

/**
 * @template H
 * @param {ConnectionPorts<H>} ports
 */
export function connection({ ask, now, timer, random, onReopen, onReread, onChange }) {
  let follows = false;
  /** Until when the stream told the page of the work: at first, when the page was drawn. */
  let followedTo = now();
  let readAt = now();
  /** Whether the last read of the page's state failed. */
  let isStale = false;
  /** Whether the stream is away for longer than one waits for it. */
  let isAway = false;
  let isLost = false;
  /** Whether a request got no answer and the server has not said since that it is there. */
  let isDoubted = false;
  /** Whether the page is out of sight and follows nothing. */
  let isResting = false;
  let isOver = false;
  /** Since when something is wrong. @type {Date | null} */
  let since = null;
  let tries = 0;
  /** The question on its way; an answer to an earlier one says nothing any more. @type {symbol | null} */
  let question = null;
  /** The way back from a loss, while the page reads its state. @type {symbol | null} */
  let returning = null;
  /** The next question, or the end of the way back. */
  const due = oneWait(timer);
  /** The end of what the stream may keep silent. */
  const silence = oneWait(timer);
  /** When the stream brought something last. */
  let heardAt = now();
  /** @type {Standing} */
  let told = { link: 'live', asOf: followedTo };

  const settle = () => {
    const link = isLost ? 'lost' : isAway || isStale ? 'quiet' : 'live';
    const asOf = link === 'live' ? told.asOf : isStale ? readAt : later(followedTo, readAt);
    if (link !== told.link || asOf !== told.asOf) {
      told = { link, asOf };
      onChange(told);
    }
  };

  const reread = () => onReread().catch((error) => console.error('yw: the page could not be read again', error));

  const isAsking = () => question !== null || due.isSet();
  /** How much longer one waits before the page says that something is wrong. */
  const patience = () => (since === null ? 0 : PATIENCE_MS - (now().getTime() - since.getTime()));

  /** @param {Date} at */
  const stopFollowing = (at) => {
    if (follows) {
      follows = false;
      followedTo = at;
    }
  };

  const awaitStream = () => silence.set(SILENCE_MS, () => {
    stopFollowing(heardAt);
    onReopen();
  });

  const put = () => {
    due.drop();
    const mine = Symbol('question');
    question = mine;
    ask().catch(() => false).then((isThere) => {
      if (question !== mine) {
        return;
      }
      question = null;
      if (isThere) {
        answered();
        return;
      }
      const left = patience();
      if (left > 0 && !isLost) {
        due.set(left, put);
        return;
      }
      stopFollowing(since ?? now());
      isLost = true;
      isDoubted = false;
      settle();
      askLater();
    });
  };

  const askLater = () => {
    due.set(reconnectDelay(tries, random), put);
    tries += 1;
  };

  /** Has the stream its time to open; one that had it is away. */
  const expectStream = () => {
    if (follows || isResting || isAsking()) {
      return;
    }
    const left = patience();
    if (left > 0) {
      due.set(left, put);
    } else {
      isAway = true;
    }
  };

  /**
   * The server is there again. The page reads its state before it is told so, for as long as one waits.
   * @param {boolean} isStreamOpen
   */
  const comeBack = (isStreamOpen) => {
    const mine = Symbol('return');
    returning = mine;
    const back = () => {
      if (returning !== mine) {
        return;
      }
      returning = null;
      due.drop();
      tries = 0;
      isLost = false;
      isAway = false;
      since = follows ? null : now();
      expectStream();
      settle();
    };
    due.set(PATIENCE_MS, back);
    if (!isStreamOpen) {
      onReopen();
    }
    reread().then(back);
  };

  /** The server is there, whether or not it lets the page follow the work. */
  const answered = () => {
    question = null;
    isDoubted = false;
    due.drop();
    if (isLost) {
      comeBack(false);
      return;
    }
    tries = 0;
    if (follows) {
      since = null;
    }
    expectStream();
    settle();
  };

  /**
   * The page follows the work from now on. What a stream brings while the server is asked for a request without an
   * answer may have been let through before the server went, and the question goes on.
   */
  const begin = () => {
    follows = true;
    if (returning !== null) {
      return;
    }
    if (!isDoubted) {
      question = null;
      due.drop();
      since = null;
    }
    if (isLost) {
      comeBack(true);
      return;
    }
    tries = 0;
    isAway = false;
    if (isStale) {
      reread();
    }
    settle();
  };

  return {
    standing: () => told,

    /** The stream is being opened, for the first time or again. */
    opening() {
      isResting = false;
      if (isOver) {
        return;
      }
      awaitStream();
      if (follows || isAsking()) {
        return;
      }
      since ??= now();
      if (isLost) {
        put();
      } else if (!isAway) {
        due.set(PATIENCE_MS, put);
      }
    },

    /** The stream brought something: the server is there, and the page follows the work. */
    hears() {
      if (isOver || isResting) {
        return;
      }
      heardAt = now();
      awaitStream();
      if (!follows) {
        begin();
      }
    },

    /** The stream broke off. */
    broke() {
      if (isOver) {
        return;
      }
      silence.drop();
      stopFollowing(now());
      since ??= now();
      if (!isAway && !isAsking()) {
        due.set(PATIENCE_MS, put);
      }
    },

    /** The server answered a request, whatever it said. */
    heard() {
      if (!isOver && isLost && returning === null) {
        answered();
      }
    },

    /** A request got no answer, or the browser says that it is offline. */
    unanswered() {
      if (isOver || isResting) {
        return;
      }
      if (returning !== null) {
        returning = null;
        stopFollowing(now());
        askLater();
      } else if (!isLost && question === null) {
        since ??= now();
        isDoubted = true;
        put();
      }
    },

    /**
     * The page read its state, or could not. While the server is being asked, a failure waits for what that
     * comes to.
     * @param {boolean} isRead
     */
    read(isRead) {
      if (isOver) {
        return;
      }
      if (isRead) {
        readAt = now();
      }
      isStale = !isRead;
      if (!isAsking()) {
        settle();
      }
    },

    /** Reads the page's state again, and asks for the server at once when it is lost. */
    again() {
      if (isOver || returning !== null) {
        return;
      }
      if (isLost) {
        put();
      } else {
        reread();
      }
    },

    /** The page is out of sight and follows nothing: that is no loss, and nothing is asked. */
    rests() {
      isResting = true;
      stopFollowing(now());
      since = null;
      question = null;
      isDoubted = false;
      returning = null;
      due.drop();
      silence.drop();
    },

    /** The session is over, which the page says in a notice of its own. */
    over() {
      isOver = true;
      question = null;
      returning = null;
      due.drop();
      silence.drop();
      isLost = false;
      isAway = false;
      isStale = false;
      settle();
    },
  };
}
