// @ts-check
/**
 * Joining a project with the link of an invitation: what the page knows of the link, what became of the
 * request to join, and what the person may do next. The secret of the link, the key of the page and the
 * token are here alone, and go with the page.
 *
 * Whoever got no answer cannot tell whether they joined, and the server shows a token once. So the same
 * request goes again with the same key, by which the server knows it and answers a token of the same
 * member. The first one may have signed the browser in, so the second one may take that session's place.
 */

import { refusalText } from './kanban-outcomes.js';
import { look, role } from './project-gateway.js';
import { flag, instant, nullable, record, text } from './shape.js';

/** @typedef {import('./server-door.js').ChangeOutcome} ChangeOutcome */

/**
 * What a link leads into, and whom this browser is signed in as.
 * @typedef {object} Invitation
 * @property {string} slug the project's
 * @property {import('./project-gateway.js').Look} look
 * @property {{ handle: string, name: string } | null} by who invites; `null` is the operator of the server
 * @property {import('./project-gateway.js').Role} role
 * @property {Date} until
 * @property {{ handle: string, project: string } | null} signedIn
 */

/** What the person fills in; `agrees`: whoever is signed in here may be signed out. @typedef {{ handle: string, name: string, login: string, agrees: boolean }} Filled */

/** A field a refusal can be about. @typedef {'handle' | 'name' | 'login'} FieldName */

/**
 * Why a request to join was refused, and the field it is about, where it is about one.
 * @typedef {{ why: string, field: FieldName | null }} Refused
 */

/**
 * Where the page stands. `unread`: the link could not be read, and can be again. `over`: nobody joins
 * from here. `checking`: no answer came, and the same request went again. `lost`: none came to that one either.
 * @typedef {{ at: 'reading' }
 *   | { at: 'unread' | 'over', why: string }
 *   | { at: 'form', invitation: Invitation, refused: Refused | null }
 *   | { at: 'joining' | 'checking' | 'lost', invitation: Invitation }
 *   | { at: 'joined', invitation: Invitation, handle: string, token: string, isSignedIn: boolean }} JoinState
 */

/** What a person reads on a page that lacks the secret of the link, or is too old to use it. */
const OPEN_AGAIN = 'Open the link of your invitation again, as it was given to you. This page alone cannot be used, as after it was loaded again.';

/** The refusals after which nobody joins from the page. @type {Readonly<Record<string, string>>} */
const ENDS = Object.freeze({
  invitation_gone: 'This link lets nobody join. It was used, it was withdrawn, or it is too old. Ask whoever invited you for a new one.',
  project_moved: 'This project moved to another server, so nobody joins it here. Ask whoever invited you for a link there.',
  project_ends: 'This project is to be deleted, so nobody joins it now. Ask whoever invited you.',
  form_expired: OPEN_AGAIN,
});

/** What a link that is used up means to somebody who may have used it themself. */
const GONE_AFTER_LOST = 'This link lets nobody join any more. If you joined with it, ask an admin for a new token. If you did not, ask for a new link.';

/** @type {Readonly<Record<FieldName, string>>} */
const RULES = Object.freeze({
  handle: 'Small letters, digits and -, 32 at most, with a letter or a digit first.',
  name: 'A name has 1 to 100 characters.',
  login: 'A login has 100 characters at most, and no spaces.',
});

/** The fields by their names in a request. @type {Readonly<Record<string, FieldName>>} */
const FIELDS = Object.freeze({ handle: 'handle', display_name: 'name', external_login: 'login' });

/** @param {Extract<ChangeOutcome, { kind: 'refused' }>} refusal @returns {Refused} */
const refusedAt = (refusal) => {
  const { code, details } = refusal;
  if (code === 'handle_taken') {
    return { why: 'This handle is taken in this project. Choose another.', field: 'handle' };
  }
  if (code === 'login_taken') {
    return { why: 'Another member has this login.', field: 'login' };
  }
  const field = code === 'invalid_request' ? FIELDS[String(details.field)] ?? null : null;
  return { why: field === null ? refusalText(refusal) : RULES[field], field };
};

/** @param {unknown} body @returns {Invitation} */
const parseInvitation = (body) => {
  const raw = record(body, 'invitation');
  const project = record(raw.project, 'invitation.project');
  return {
    slug: text(project.slug, 'invitation.project.slug'),
    look: look(project, 'invitation.project'),
    by: nullable((value, path) => {
      const by = record(value, path);
      return { handle: text(by.handle, `${path}.handle`), name: text(by.name, `${path}.name`) };
    })(raw.by, 'invitation.by'),
    role: role(raw.role, 'invitation.role'),
    until: instant(raw.expires_at, 'invitation.expires_at'),
    signedIn: nullable((value, path) => {
      const who = record(value, path);
      return { handle: text(who.handle, `${path}.handle`), project: text(who.project, `${path}.project`) };
    })(raw.signed_in, 'invitation.signed_in'),
  };
};

/** @param {unknown} body @param {Invitation} invitation @returns {JoinState} */
const joinedAs = (body, invitation) => {
  const raw = record(body, 'joined');
  return {
    at: 'joined',
    invitation,
    handle: text(record(raw.member, 'joined.member').handle, 'joined.member.handle'),
    token: text(raw.token, 'joined.token'),
    isSignedIn: flag(raw.is_signed_in, 'joined.is_signed_in'),
  };
};

/** @typedef {ReturnType<typeof joinDesk>} JoinDesk */

/**
 * @param {object} deps
 * @param {string | null} deps.secret of the link; `null` where the address had none
 * @param {string} deps.key by which the server knows a request of this page that comes again
 * @param {(change: import('./server-door.js').Change) => Promise<ChangeOutcome>} deps.send
 * @param {() => void} deps.onChange
 */
export function joinDesk({ secret, key, send, onChange }) {
  /** @type {JoinState} */
  let state = { at: 'reading' };
  /** The request to join that got no answer yet. @type {Readonly<Record<string, unknown>>} */
  let sent = {};

  /** @param {JoinState} next */
  const stand = (next) => {
    state = next;
    onChange();
  };

  /**
   * Reads what the link leads into.
   * @param {Refused | null} [refused] what the form says beside it
   */
  const read = async (refused = null) => {
    const outcome = await send({ method: 'POST', path: '/join/look', body: { secret } });
    if (outcome.kind === 'ok') {
      stand({ at: 'form', invitation: parseInvitation(outcome.body), refused });
      return;
    }
    const end = outcome.kind === 'refused' ? ENDS[outcome.code] : undefined;
    stand(end === undefined
      ? { at: 'unread', why: outcome.kind === 'refused' ? refusalText(outcome) : 'No answer came.' }
      : { at: 'over', why: end });
  };

  /**
   * Asks to join as `sent` says, and stands where the answer leads; answers whether one came.
   * @param {Invitation} invitation
   * @param {boolean} isRepeated
   */
  const ask = async (invitation, isRepeated) => {
    const outcome = await send({ method: 'POST', path: '/join', body: sent });
    if (outcome.kind === 'ok') {
      stand(joinedAs(outcome.body, invitation));
      return true;
    }
    if (outcome.kind !== 'refused') {
      return false;
    }
    const { code } = outcome;
    if (code === 'signed_in_already') {
      await read({ why: 'Somebody signed in in this browser meanwhile. Say whether they may be signed out here.', field: null });
    } else if (isRepeated && code === 'invitation_gone') {
      stand({ at: 'over', why: GONE_AFTER_LOST });
    } else {
      const end = ENDS[code];
      stand(end === undefined ? { at: 'form', invitation, refused: refusedAt(outcome) } : { at: 'over', why: end });
    }
    return true;
  };

  /** Asks the same once more. @param {Invitation} invitation */
  const check = async (invitation) => {
    stand({ at: 'checking', invitation });
    if (!await ask(invitation, true)) {
      stand({ at: 'lost', invitation });
    }
  };

  return {
    state: () => state,

    /** Reads what the link leads into, where the page has one. */
    async look() {
      if (secret === null) {
        stand({ at: 'over', why: OPEN_AGAIN });
        return;
      }
      await read();
    },

    /** Joins, where the form is shown. @param {Filled} filled */
    async join({ handle, name, login, agrees }) {
      if (state.at !== 'form') {
        return;
      }
      const { invitation } = state;
      const asked = {
        secret,
        key,
        handle: handle.trim(),
        display_name: name.trim(),
        ...(login.trim() === '' ? {} : { external_login: login.trim() }),
      };
      sent = { ...asked, replaces_session: agrees };
      stand({ at: 'joining', invitation });
      if (!await ask(invitation, false)) {
        sent = { ...asked, replaces_session: true };
        await check(invitation);
      }
    },

    /** Asks again whether the person joined, once no answer came. */
    async checkAgain() {
      if (state.at === 'lost') {
        await check(state.invitation);
      }
    },
  };
}
