// @ts-check
/**
 * Signing a browser in with a link: whom its ticket signs in, what became of the request, and what the
 * person may do next. The ticket is here alone, and goes with the page.
 *
 * Nobody is signed in as another member before they say so. A link of somebody else would have the person
 * work as whoever made it, and only the person can tell that they did not make it.
 */

import { endOf, source, withoutTicket } from './enter-words.js';
import { refusalText } from './kanban-outcomes.js';
import { look } from './project-gateway.js';
import { id, list, nullable, record, text } from './shape.js';
import { namedOf, signedIn } from './signed-in-here.js';
import { tr } from './translate.js';

/** @typedef {import('./enter-words.js').End} End */
/** @typedef {import('./enter-words.js').Source} Source */
/** @typedef {import('./signed-in-here.js').SignedIn} SignedIn */

/**
 * A member whom a ticket signs in.
 * @typedef {object} Entrant
 * @property {string} member the id of the member, which another project may give too
 * @property {{ handle: string, name: string }} who
 * @property {string} slug the project's
 * @property {import('./project-gateway.js').Look} look
 */

/**
 * What a ticket does, and whom this browser is signed in as.
 * @typedef {object} Entry
 * @property {Source} by where its link came from
 * @property {readonly Entrant[]} members whom it signs in, of whom the person chooses who they are
 * @property {SignedIn | null} signedIn
 */

/**
 * Where the page stands. `unread`: the link could not be read, and can be again. `leaving`: the browser is
 * signed in and goes to the page that the link leads to.
 * @typedef {{ at: 'reading' | 'leaving' }
 *   | { at: 'unread', why: string }
 *   | { at: 'over', by: Source } & End
 *   | { at: 'form', entry: Entry, refused: string | null }
 *   | { at: 'entering', entry: Entry }} EnterState
 */

const NO_ANSWER = tr('No answer came. Sign in again.');

/** @type {import('./shape.js').Parse<Entrant>} */
const entrant = (value, path) => {
  const raw = record(value, path);
  const project = record(raw.project, `${path}.project`);
  return {
    member: String(id(raw.member, `${path}.member`)),
    who: { handle: text(raw.handle, `${path}.handle`), name: text(raw.name, `${path}.name`) },
    slug: text(project.slug, `${path}.project.slug`),
    look: look(project, `${path}.project`),
  };
};

/** @param {unknown} body @returns {Entry} */
const parseEntry = (body) => {
  const raw = record(body, 'entry');
  return {
    by: source(raw.by, 'entry.by'),
    members: list(entrant)(raw.members, 'entry.members'),
    signedIn: nullable(signedIn)(raw.signed_in, 'entry.signed_in'),
  };
};

/** Whether the browser is signed in already as this member. @param {Entrant} one @param {SignedIn | null} held */
export const isInAlready = ({ member, slug }, held) => held?.member === member && held.project === slug;

/** @typedef {ReturnType<typeof enterDesk>} EnterDesk */

/**
 * @param {object} deps
 * @param {string | null} deps.ticket of the link; `null` where the address had none
 * @param {Source} deps.by where the address says that its link came from. Anybody can write that there, so it
 *   chooses no more than the words about a link that is of no use
 * @param {boolean} deps.isPlain whether the page came over plain http, as from a server on this computer
 * @param {(change: import('./server-door.js').Change) => Promise<import('./server-door.js').ChangeOutcome>} deps.send
 * @param {(member: string) => void} deps.note has the tab note that somebody else signs in in a member's place
 * @param {(member: string) => void} deps.forget has the tab forget what a member typed in it, who is signed out
 * @param {() => void} deps.leave goes to the page that the link leads to
 * @param {() => void} deps.onChange
 */
export function enterDesk({ ticket, by, isPlain, send, note, forget, leave, onChange }) {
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

  /** @param {Entrant} one @param {SignedIn | null} signsOut whom the person agrees to sign out here */
  const ask = ({ member, slug }, signsOut) => send({
    method: 'POST',
    path: '/enter',
    body: { ticket, member: Number(member), project: slug, signs_out: namedOf(signsOut) },
  });

  return {
    state: () => state,

    /** Reads whom the ticket signs in, where the page has one. */
    async look() {
      if (ticket === null) {
        stand({ at: 'over', by, ...withoutTicket(by) });
        return;
      }
      const outcome = await send({ method: 'POST', path: '/enter/look', body: { ticket } });
      if (outcome.kind === 'ok') {
        const entry = parseEntry(outcome.body);
        const [one, ...others] = entry.members;
        if (one !== undefined && others.length === 0 && isInAlready(one, entry.signedIn)) {
          // They stay signed in whatever comes of it. That they used the link shows who is at the browser now.
          await ask(one, null);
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
      const end = endOf(by, outcome.code, { isJustOpened: true, isPlain, isUnsure });
      stand(end === null ? { at: 'unread', why: refusalText(outcome) } : { at: 'over', by, ...end });
    },

    /**
     * Signs in, where the form is shown.
     * @param {Entrant} one whom the person chose
     * @param {boolean} agrees that whoever the form names is signed out here
     */
    async enter(one, agrees) {
      if (state.at !== 'form') {
        return;
      }
      const { entry } = state;
      const signsOut = agrees ? entry.signedIn : null;
      stand({ at: 'entering', entry });
      if (signsOut !== null) {
        note(signsOut.member);
      }
      const outcome = await ask(one, signsOut);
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
      const end = endOf(entry.by, code, { isJustOpened: false, isPlain, isUnsure });
      stand(end === null ? { at: 'form', entry, refused: refusalText(outcome) } : { at: 'over', by: entry.by, ...end });
    },
  };
}
