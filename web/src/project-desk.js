// @ts-check
/**
 * The project as its page knows it, and the changes a person makes there. What the page knows is read
 * again after each change, whatever came of it. A token that a change issues goes to whoever asked for
 * it and is in nothing the page knows.
 */

import { SESSION_ENDED, refusalText } from './kanban-outcomes.js';
import { newestRead } from './newest-read.js';
import { look, memberPath, parseInvited, parseRemoved, parseToken, parseWithdrawn } from './project-gateway.js';

/** @typedef {import('./project-gateway.js').Project} Project */
/** @typedef {import('./project-gateway.js').Look} Look */

/**
 * What is known of the project. `failed`: it could not be read the last time, and `project` is what was
 * known before.
 * @typedef {{ status: 'reading' | 'shown' | 'failed', project: Project | null }} KnownProject
 */

/**
 * What a change came to: made, with what it answered; or not, and why.
 * @template T
 * @typedef {{ kind: 'made', value: T } | { kind: 'refused', why: string }} Answer
 */

/** A field that the form of a new project can be refused for. @typedef {'name' | 'slug'} NewProjectField */

/** What a refusal of each field of a new project says. @type {Readonly<Record<NewProjectField, string>>} */
const RULES = Object.freeze({
  name: 'A name is one line of 60 characters at most, with no invisible ones.',
  slug: 'A slug is small letters, digits and -, 32 at most, with a letter or a digit first.',
});

/** The refusal of a look that was given in place of one the project does not have any more. */
const CHANGED_MEANWHILE = 'project_changed_meanwhile';

/** @typedef {ReturnType<typeof projectDesk>} ProjectDesk */

/**
 * @param {object} deps
 * @param {import('./project-gateway.js').ProjectGateway} deps.gateway
 * @param {() => void} deps.onChange
 * @param {() => void} deps.onSignedOut
 */
export function projectDesk({ gateway, onChange, onSignedOut }) {
  /** @type {KnownProject} */
  let state = { status: 'reading', project: null };

  /** @param {KnownProject} next */
  const know = (next) => {
    state = next;
    onChange();
  };

  const read = newestRead({
    ask: gateway.project,
    onAnswer: (outcome) => know(outcome.kind === 'ok' ? { status: 'shown', project: outcome.value } : { ...state, status: 'failed' }),
    onSignedOut,
  });

  /** Reads the project again, where nobody waits for it. */
  const readAside = () => {
    read().catch((error) => console.error('yw: the project could not be read', error));
  };

  /** The project looks so from now on. @param {Look} now */
  const looks = (now) => know({ ...state, project: state.project === null ? null : { ...state.project, look: now } });

  /**
   * @template T
   * @param {import('./server-door.js').Change} change
   * @param {(body: unknown) => T} parse
   * @param {string} unanswered what is said when no answer came
   * @returns {Promise<Answer<T> & { refusal?: { code: string, details: Readonly<Record<string, unknown>> } }>}
   */
  const make = async (change, parse, unanswered) => {
    const outcome = await gateway.send(change);
    switch (outcome.kind) {
      case 'ok':
        return { kind: 'made', value: parse(outcome.body) };
      case 'signed-out':
        onSignedOut();
        return { kind: 'refused', why: SESSION_ENDED };
      case 'refused':
        return { kind: 'refused', why: refusalText(outcome), refusal: outcome };
      default:
        return { kind: 'refused', why: unanswered };
    }
  };

  /**
   * Makes a change after which the project is read again, and answers without waiting for it.
   * @template T
   * @param {Parameters<typeof make<T>>} asked
   * @returns {Promise<Answer<T>>}
   */
  const makeAndRead = async (...asked) => {
    const answer = await make(...asked);
    readAside();
    return answer.kind === 'made' ? answer : { kind: 'refused', why: answer.why };
  };

  /**
   * Reads what the page does not keep; `null` when it could not be read.
   * @template T
   * @param {(signal: AbortSignal) => Promise<import('./server-door.js').ReadOutcome<T>>} ask
   * @returns {Promise<T | null>}
   */
  const readOnce = async (ask) => {
    const outcome = await ask(new AbortController().signal);
    if (outcome.kind === 'signed-out') {
      onSignedOut();
    }
    return outcome.kind === 'ok' ? outcome.value : null;
  };

  return {
    state: () => state,
    read,

    /**
     * Gives the project another look. Where somebody else gave it one since the person began, nothing is
     * changed and the page knows the look it has now, which says enough.
     * @param {Look} to
     * @param {Look} was the look the person saw
     * @returns {Promise<Answer<Look>>}
     */
    async saveLook(to, was) {
      const answer = await make(
        { method: 'PATCH', path: '/project', body: { ...to, was } },
        (body) => look(body, 'saved'),
        'No answer came, so it may or may not be saved. Save it again as it is.',
      );
      if (answer.kind === 'made') {
        looks(answer.value);
        return answer;
      }
      if (answer.refusal?.code === CHANGED_MEANWHILE) {
        looks(look(answer.refusal.details.now, 'details.now'));
        return { kind: 'refused', why: '' };
      }
      return { kind: 'refused', why: answer.why };
    },

    /** What a member holds; `null` when it could not be read. @param {string} handle */
    holdings: (handle) => readOnce((signal) => gateway.holdings(handle, signal)),

    /** What goes with the project once it is deleted; `null` when it could not be read. */
    stake: () => readOnce(gateway.stake),

    /**
     * Gives a person another role, and answers once the list shows it.
     * @param {import('./project-gateway.js').Person} person as the viewer sees them
     * @param {import('./project-gateway.js').Role} role
     * @returns {Promise<string>} why it was not made; empty when it was
     */
    async changeRole({ handle, role: was }, role) {
      const answer = await make(
        { method: 'PATCH', path: memberPath(handle), body: { role, was } },
        () => null,
        'No answer came, so it may or may not be changed. Look at the list before you try again.',
      );
      await read();
      return answer.kind === 'made' ? '' : answer.why;
    },

    /** Removes a member or an integration. @param {string} handle */
    remove: (handle) => makeAndRead(
      { method: 'DELETE', path: memberPath(handle) },
      parseRemoved,
      'No answer came, so they may or may not be removed. Look at the list before you try again.',
    ),

    /** Takes the tokens of a member back and issues a new one, which is answered. @param {string} handle */
    newToken: (handle) => makeAndRead(
      { method: 'POST', path: `${memberPath(handle)}/tokens` },
      parseToken,
      'No answer came. The tokens they have may not work any more, and nobody has a new one. Make a new token again.',
    ),

    /** Adds an integration and answers its token. @param {{ name: string, handle: string }} integration */
    addIntegration: ({ name, handle }) => makeAndRead(
      { method: 'POST', path: '/project/members', body: { handle, display_name: name, role: 'importer' } },
      parseToken,
      `No answer came. If ${handle} is in the list now, make a new token for it. If it is not, add it again.`,
    ),

    /**
     * Makes an invitation and answers the secret of its link.
     * @param {{ role: import('./project-gateway.js').Role, email: string }} asked `email` is empty where no mail is to go
     */
    invite: ({ role, email }) => makeAndRead(
      { method: 'POST', path: '/project/invitations', body: { role, ...(email === '' ? {} : { email }) } },
      parseInvited,
      'No answer came. If there is a new invitation in the list, nobody was shown its link: withdraw it, and invite again.',
    ),

    /** Withdraws an invitation, and answers who had joined with it by then. @param {number} id */
    withdraw: (id) => makeAndRead(
      { method: 'DELETE', path: `/project/invitations/${id}` },
      parseWithdrawn,
      'No answer came, so it may or may not be withdrawn. Look at the list before you try again.',
    ),

    /**
     * Begins the deletion of the project, and answers once the page shows it.
     * @param {string} slug the project's, as the person typed it
     * @returns {Promise<string>} why it did not begin; empty when it did
     */
    async end(slug) {
      const answer = await make(
        { method: 'POST', path: '/project/end', body: { slug } },
        () => null,
        'No answer came. If a notice above says that the project is to be deleted, it began. If there is none, try again.',
      );
      await read();
      return answer.kind === 'made' ? '' : answer.why;
    },

    /**
     * Makes another project on this server, whose admin the person is, and answers their token there. The
     * same request may be sent again with its key: it makes no second project.
     * @param {{ name: string, slug: string, colour: Look['colour'], key: string }} asked a blank name is none
     * @returns {Promise<{ kind: 'made', value: string } | { kind: 'refused', why: string, field: NewProjectField | null }>}
     */
    async makeProject({ name, slug, colour, key }) {
      const answer = await make(
        { method: 'POST', path: '/projects', body: { name: name.trim() === '' ? null : name.trim(), slug, colour, key } },
        parseToken,
        'No answer came, so the project may or may not be made. Send this again as it is: it is made once.',
      );
      if (answer.kind === 'made') {
        return answer;
      }
      const { why, refusal } = answer;
      if (refusal?.code === 'project_exists') {
        return { kind: 'refused', why: `There is a project called ${slug} on this server already. Choose another slug.`, field: 'slug' };
      }
      const named = refusal?.code === 'invalid_request' ? refusal.details.field : null;
      return named === 'slug' || named === 'name' ? { kind: 'refused', why: RULES[named], field: named } : { kind: 'refused', why, field: null };
    },

    /**
     * Signs the browser in as the member of `token`, in place of the viewer.
     * @param {string} token
     * @returns {Promise<string>} why it is not; empty when it is
     */
    async signInAs(token) {
      const answer = await make(
        { method: 'POST', path: '/session', body: { token } },
        () => null,
        'No answer came, so this browser may be signed in there or still here. Load the page again to see.',
      );
      return answer.kind === 'made' ? '' : answer.why;
    },
  };
}
