// @ts-check
/**
 * Signing a browser in with the link that a terminal makes: whom its ticket signs in, what became of the
 * request, and what the person may do next. The ticket is here alone, and goes with the page.
 *
 * Nobody is signed in before they say so. A link of somebody else would have the person work as whoever
 * made it, and only the person can tell that they did not make it.
 */

import { refusalText } from './kanban-outcomes.js';
import { look } from './project-gateway.js';
import { id, nullable, record, text } from './shape.js';
import { namedOf, signedIn } from './signed-in-here.js';
import { tr } from './translate.js';

/** @typedef {import('./signed-in-here.js').SignedIn} SignedIn */

/**
 * Whom a ticket signs in, and whom this browser is signed in as.
 * @typedef {object} Entry
 * @property {string} member the id of the member
 * @property {{ handle: string, name: string }} who
 * @property {string} slug the project's
 * @property {import('./project-gateway.js').Look} look
 * @property {SignedIn | null} signedIn
 */

/**
 * Why nobody signs in from the page. `warning`: what else the person should know; `mayBeIn`: they may be
 * signed in with this very link.
 * @typedef {{ why: string, warning: string | null, mayBeIn: boolean }} End
 */

/**
 * Where the page stands. `unread`: the link could not be read, and can be again. `leaving`: the browser is
 * signed in and goes to the page that the link leads to.
 * @typedef {{ at: 'reading' | 'leaving' }
 *   | { at: 'unread', why: string }
 *   | { at: 'over' } & End
 *   | { at: 'form', entry: Entry, refused: string | null }
 *   | { at: 'entering', entry: Entry }} EnterState
 */

/** @type {End} */
const OPEN_AGAIN = Object.freeze({
  why: tr('This page alone signs nobody in, as after it was loaded again.'), warning: null, mayBeIn: false,
});

/** The refusals after which nobody signs in from the page. @type {Readonly<Record<string, End>>} */
const ENDS = Object.freeze({
  ticket_gone: {
    why: tr('This link signs nobody in any more. It works once and for one minute, and a newer one ends it.'),
    warning: tr('If you did not open it before, somebody else may have. Then have an admin of your project make a new token for you.'),
    mayBeIn: false,
  },
  form_expired: OPEN_AGAIN,
});

/**
 * What it means that the page, just opened, is not known to the server. Over plain http some browsers keep
 * no cookie marked for https alone, as the page's is.
 * @type {End}
 */
const COOKIE_LOST = Object.freeze({
  why: tr('This browser kept no cookie of this page, so nobody can sign in here. Older versions of Safari keep none from an address that begins with http://.'),
  warning: tr('Open it in another browser: yw open --print shows a link at a terminal.'),
  mayBeIn: false,
});

/** What a ticket that is used up means to somebody who may have used it themself. @type {End} */
const GONE_AFTER_LOST = Object.freeze({
  why: tr('This link is used up, so you may be signed in already. Open the page to see.'), warning: null, mayBeIn: true,
});

const NO_ANSWER = tr('No answer came. Sign in again.');

/** @param {unknown} body @returns {Entry} */
const parseEntry = (body) => {
  const raw = record(body, 'entry');
  const project = record(raw.project, 'entry.project');
  return {
    member: String(id(raw.member, 'entry.member')),
    who: { handle: text(raw.handle, 'entry.handle'), name: text(raw.name, 'entry.name') },
    slug: text(project.slug, 'entry.project.slug'),
    look: look(project, 'entry.project'),
    signedIn: nullable(signedIn)(raw.signed_in, 'entry.signed_in'),
  };
};

/** Whether the browser is signed in already as whom the ticket signs in. @param {Entry} entry */
const isInAlready = ({ member, slug, signedIn: held }) => held?.member === member && held.project === slug;

/** @typedef {ReturnType<typeof enterDesk>} EnterDesk */

/**
 * @param {object} deps
 * @param {string | null} deps.ticket of the link; `null` where the address had none
 * @param {boolean} deps.isPlain whether the page came over plain http, as from a server on this computer
 * @param {(change: import('./server-door.js').Change) => Promise<import('./server-door.js').ChangeOutcome>} deps.send
 * @param {(member: string) => void} deps.note has the tab note that somebody else signs in in a member's place
 * @param {(member: string) => void} deps.forget has the tab forget what a member typed in it, who is signed out
 * @param {() => void} deps.leave goes to the page that the link leads to
 * @param {() => void} deps.onChange
 */
export function enterDesk({ ticket, isPlain, send, note, forget, leave, onChange }) {
  /** @type {EnterState} */
  let state = { at: 'reading' };
  /** Whether any request to sign in got no answer, so the browser may be signed in. */
  let isUnsure = false;

  /** @param {EnterState} next */
  const stand = (next) => {
    state = next;
    onChange();
  };

  const goOn = () => {
    stand({ at: 'leaving' });
    leave();
  };

  return {
    state: () => state,

    /** Reads whom the ticket signs in, where the page has one. */
    async look() {
      if (ticket === null) {
        stand({ at: 'over', ...OPEN_AGAIN });
        return;
      }
      const outcome = await send({ method: 'POST', path: '/enter/look', body: { ticket } });
      if (outcome.kind === 'ok') {
        const entry = parseEntry(outcome.body);
        if (isInAlready(entry)) {
          goOn();
        } else {
          stand({ at: 'form', entry, refused: null });
        }
        return;
      }
      if (outcome.kind !== 'refused') {
        stand({ at: 'unread', why: tr('No answer came.') });
        return;
      }
      const end = isPlain && outcome.code === 'form_expired' ? COOKIE_LOST : ENDS[outcome.code];
      stand(end === undefined ? { at: 'unread', why: refusalText(outcome) } : { at: 'over', ...end });
    },

    /** Signs in, where the form is shown. @param {boolean} agrees that whoever the form names is signed out here */
    async enter(agrees) {
      if (state.at !== 'form') {
        return;
      }
      const { entry } = state;
      const signsOut = agrees ? entry.signedIn : null;
      stand({ at: 'entering', entry });
      if (signsOut !== null) {
        note(signsOut.member);
      }
      const outcome = await send({ method: 'POST', path: '/enter', body: { ticket, signs_out: namedOf(signsOut) } });
      if (outcome.kind === 'ok') {
        if (signsOut !== null) {
          forget(signsOut.member);
        }
        goOn();
        return;
      }
      if (outcome.kind !== 'refused') {
        isUnsure = true;
        stand({ at: 'form', entry, refused: NO_ANSWER });
        return;
      }
      const { code, details } = outcome;
      if (code === 'signed_in_already') {
        stand({
          at: 'form',
          entry: { ...entry, signedIn: signedIn(details.signed_in, 'details.signed_in') },
          refused: tr('Somebody else signed in in this browser meanwhile. Say whether they may be signed out here.'),
        });
        return;
      }
      const end = isUnsure && code === 'ticket_gone' ? GONE_AFTER_LOST : ENDS[code];
      stand(end === undefined ? { at: 'form', entry, refused: refusalText(outcome) } : { at: 'over', ...end });
    },
  };
}
