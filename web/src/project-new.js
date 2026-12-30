// @ts-check
/**
 * The part of the project's page another project is made from, on a server that lets admins do it. The
 * person is its first admin and is shown their token for it once. A browser is signed in to one project,
 * so opening the new one leaves this one, and says so first.
 */

import { AskFirst } from './ask-first.js';
import { Field } from './kanban-form-parts.js';
import { Lock } from './kanban-form-sending.js';
import { COLOURS } from './kanban-labels.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { Colours, LONGEST_NAME } from './project-look.js';
import { LONGEST_SLUG, slugOf } from './project-slug.js';
import { Part } from './settings-part.js';
import { ShownOnce } from './shown-once.js';
import { useMaking } from './use-making.js';

/** @typedef {import('./project-desk.js').ProjectDesk} ProjectDesk */
/** @typedef {import('./project-desk.js').NewProjectField} NewProjectField */

/** A project just made, and the person's token for it. @typedef {{ slug: string, token: string }} Made */

/**
 * How a person leaves this project for another one in the same browser.
 * @typedef {object} Leaving
 * @property {() => boolean} losesWords whether they typed something in this tab that is not sent
 * @property {() => void} toBoard forgets what they typed here and shows the board of the project the browser is
 *   signed in to now
 */

const PART = Object.freeze({
  id: 'project-new',
  title: 'Another project',
  says: 'A project of its own on this server, with people, items and settings apart from this one. You are its first admin.',
});

/** What is said when the page itself went wrong. @param {unknown} error */
const broken = (error) => console.error('yw: the project could not be made', error);

/** @param {{ desk: ProjectDesk, newKey: () => string, onMade: (made: Made) => void, close: () => void }} props */
function Make({ desk, newKey, onMade, close }) {
  const making = useMaking(() => {});
  const [key] = useState(newKey);
  const [name, setName] = useState('');
  const [ownSlug, setOwnSlug] = useState(/** @type {string | null} */ (null));
  const [colour, setColour] = useState(/** @type {typeof COLOURS[number]} */ (COLOURS[0]));
  const [refused, setRefused] = useState(/** @type {NewProjectField | null} */ (null));
  const fields = { name: useRef(/** @type {HTMLInputElement | null} */ (null)), slug: useRef(/** @type {HTMLInputElement | null} */ (null)) };
  const slug = ownSlug ?? slugOf(name);
  useLayoutEffect(() => {
    if (refused !== null && !making.busy) {
      fields[refused].current?.focus();
    }
  }, [refused, making.busy]);

  /** @param {NewProjectField} field @param {(typed: string) => void} take */
  const typing = (field, take) => ({
    ref: fields[field],
    'aria-invalid': refused === field ? 'true' : undefined,
    'aria-describedby': `new-project-${field}-hint`,
    onInput: (/** @type {Event} */ { currentTarget }) => {
      if (currentTarget instanceof HTMLInputElement) {
        take(currentTarget.value);
      }
    },
  });
  return h(AskFirst, {
    title: 'New project',
    send: 'Make the project',
    making,
    submit: () => {
      setRefused(null);
      making.make(async () => {
        const answer = await desk.makeProject({ name, slug: slug.trim(), colour, key });
        if (answer.kind === 'refused') {
          setRefused(answer.field);
          return answer.why;
        }
        onMade({ slug: slug.trim(), token: answer.value });
        return '';
      }).catch(broken);
    },
    close,
    children: h(Lock, {
      busy: making.busy,
      children: [
        h(Field, {
          key: 'name',
          id: 'new-project-name',
          label: 'Name',
          hint: `How everybody sees it, ${LONGEST_NAME} characters at most. An admin can change it at any time.`,
          children: h('input', { class: 'input', id: 'new-project-name', maxLength: LONGEST_NAME, autocomplete: 'off', value: name, ...typing('name', setName) }),
        }),
        h(Field, {
          key: 'slug',
          id: 'new-project-slug',
          label: 'Slug',
          hint: `What commands and addresses call it: small letters, digits and -, ${LONGEST_SLUG} at most. It never changes.`,
          children: h('input', {
            class: 'input mono',
            id: 'new-project-slug',
            required: true,
            maxLength: LONGEST_SLUG,
            autocomplete: 'off',
            autocapitalize: 'none',
            spellcheck: false,
            value: slug,
            ...typing('slug', setOwnSlug),
          }),
        }),
        h(Colours, { key: 'colour', name: 'new-colour', chosen: colour, choose: setColour }),
      ],
    }),
  });
}

/** @param {{ desk: ProjectDesk, here: string, made: Made, leaving: Leaving, close: () => void }} props `here` is the slug of this project */
function GoThere({ desk, here, made, leaving, close }) {
  const making = useMaking(leaving.toBoard);
  return h(AskFirst, {
    title: `Open the board of ${made.slug}?`,
    send: 'Open its board',
    making,
    submit: () => { making.make(() => desk.signInAs(made.token)).catch(broken); },
    close,
    children: [
      h('p', { key: 'leaves' }, `This browser signs out of ${here} and in to ${made.slug}: it is in one project at a time. To come back, sign in with your token for ${here}.`),
      leaving.losesWords() ? h('p', { key: 'words' }, 'What you typed in this tab and did not send is forgotten.') : null,
    ],
  });
}

/**
 * @param {{
 *   desk: ProjectDesk,
 *   here: string,
 *   newKey: () => string,
 *   copy: import('./secret-text.js').Copy | null,
 *   leaving: Leaving,
 * }} props
 */
export function NewProject({ desk, here, newKey, copy, leaving }) {
  const [step, setStep] = useState(/** @type {'none' | 'form' | 'token' | 'leaving'} */ ('none'));
  const [made, setMade] = useState(/** @type {Made | null} */ (null));
  const close = () => setStep('none');
  return h(
    Part,
    PART,
    h('p', { key: 'made', class: 'project-meanwhile', role: 'status' }, made !== null && step === 'none'
      ? `${made.slug} is made. Sign in with your token for it to work there.`
      : null),
    h('button', { type: 'button', class: 'btn', key: 'new', onClick: () => setStep('form') }, 'New project…'),
    step === 'form' ? h(Make, {
      key: 'form',
      desk,
      newKey,
      onMade: (project) => {
        setMade(project);
        setStep('token');
      },
      close,
    }) : null,
    made !== null && step === 'token' ? h(ShownOnce, {
      key: 'token',
      title: `Your token for ${made.slug}`,
      secret: made.token,
      copy,
      close: () => setStep('leaving'),
      children: h('p', {}, `You sign in to ${made.slug} with it, here and on your machines. It is another one than your token for ${here}.`),
    }) : null,
    made !== null && step === 'leaving' ? h(GoThere, { key: 'leaving', desk, here, made, leaving, close }) : null,
  );
}
