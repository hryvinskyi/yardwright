// @ts-check
/**
 * Making another project on this server, whose first admin the person is, and going on in it. The token
 * they get there goes to whoever asked for it and is kept nowhere.
 */

import { changesWith } from './project-change.js';
import { RULES, fieldOf } from './project-fields.js';
import { parseToken } from './project-gateway.js';
import { tr } from './translate.js';

/** @typedef {import('./project-fields.js').ProjectField} ProjectField */

/**
 * What a person asks for; a blank name is none. By its key the server knows the same request when it
 * comes again.
 * @typedef {{ name: string, slug: string, colour: import('./project-gateway.js').Colour, key: string }} AskedProject
 */

/**
 * What came of it: made, with the person's token; not made, and why, with the field it is about; or
 * `lost`, while nobody here knows whether it is made.
 * @typedef {{ kind: 'made', value: string } | { kind: 'refused', why: string, field: ProjectField | null } | { kind: 'lost', why: string }} NewProjectAnswer
 */

/** What is said of a slug that another project has. @param {string} slug */
const takenText = (slug) => tr('There is a project called {slug} on this server already. Choose another slug.', { slug });

/** The same after an answer was lost: the project may be the one the person asked for. @param {string} slug */
const maybeYoursText = (slug) => tr('There is a project called {slug} on this server. If it is the one you asked for, its token cannot be shown any more: ask the operator of the server for a new one. If it is not, choose another slug.', { slug });

/** @typedef {ReturnType<typeof newProjectDesk>} NewProjectDesk */

/** @param {Parameters<typeof changesWith>[0]} deps */
export function newProjectDesk(deps) {
  const change = changesWith(deps);

  return {
    /**
     * Makes the project.
     * @param {AskedProject} asked
     * @param {boolean} isRepeated whether the same request got no answer before
     * @returns {Promise<NewProjectAnswer>}
     */
    async make({ name, slug, colour, key }, isRepeated) {
      const answer = await change(
        { method: 'POST', path: '/projects', body: { name: name.trim() === '' ? null : name.trim(), slug, colour, key } },
        parseToken,
        tr('No answer came, so the project may or may not be made. Send this again as it is: it is made once.'),
      );
      if (answer.kind !== 'refused') {
        return answer;
      }
      const { why, refusal } = answer;
      if (refusal?.code === 'project_exists') {
        return { kind: 'refused', why: (isRepeated ? maybeYoursText : takenText)(slug), field: 'slug' };
      }
      const field = fieldOf(refusal);
      if (field !== null) {
        return { kind: 'refused', why: RULES[field], field };
      }
      return isRepeated ? { kind: 'lost', why } : { kind: 'refused', why, field };
    },

    /**
     * Signs the browser in as the member of `token`, in place of the viewer.
     * @param {string} token
     * @returns {Promise<string>} why it is not; empty when it is
     */
    async signInAs(token) {
      const answer = await change(
        { method: 'POST', path: '/session', body: { token } },
        () => null,
        tr('No answer came, so this browser may be signed in there or still here. Load the page again to see.'),
      );
      return answer.kind === 'made' ? '' : answer.why;
    },
  };
}
