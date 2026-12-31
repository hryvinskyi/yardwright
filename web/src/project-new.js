// @ts-check
/**
 * The part of the project's page another project is made from, on a server that lets admins do it. The
 * person is its first admin and is shown their token for it once. A browser is signed in to one project,
 * so opening the new one leaves this one, and says so first.
 */

import { AskFirst } from './ask-first.js';
import { Field } from './kanban-form-parts.js';
import { Lock } from './kanban-form-sending.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { LONGEST_NAME } from './project-fields.js';
import { Colours } from './project-look.js';
import { LONGEST_SLUG, slugOf } from './project-slug.js';
import { Part } from './settings-part.js';
import { ShownOnce } from './shown-once.js';
import { tr } from './translate.js';
import { useMaking } from './use-making.js';

/** @typedef {import('./new-project-desk.js').NewProjectDesk} NewProjectDesk */
/** @typedef {import('./project-fields.js').ProjectField} ProjectField */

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
  title: tr('Another project'),
  says: tr('A project of its own on this server, with people, items and settings apart from this one. You are its first admin.'),
});

/** What is said when the page itself went wrong. @param {unknown} error */
const broken = (error) => console.error('yw: the project could not be made', error);

/**
 * What the person began to ask for. `ownSlug` is the slug they wrote themself; `lost` says that it was
 * sent and no answer came, and is empty otherwise.
 * @typedef {{ name: string, ownSlug: string | null, colour: import('./project-gateway.js').Colour, key: string, lost: string }} Draft
 */

/** @param {string} key @returns {Draft} */
const begun = (key) => ({ name: '', ownSlug: null, colour: 'gray', key, lost: '' });

/**
 * The form. What was sent without an answer is locked and can only be sent again as it is: something else
 * could make a second project.
 * @param {{ desk: NewProjectDesk, draft: Draft, edit: (change: Partial<Draft>) => void, newKey: () => string, onMade: (made: Made) => void, close: () => void }} props
 */
function Make({ desk, draft, edit, newKey, onMade, close }) {
  const making = useMaking(() => {});
  const [refused, setRefused] = useState(/** @type {ProjectField | null} */ (null));
  const fields = { name: useRef(/** @type {HTMLInputElement | null} */ (null)), slug: useRef(/** @type {HTMLInputElement | null} */ (null)) };
  const { name, ownSlug, colour, key, lost } = draft;
  const slug = ownSlug ?? slugOf(name);
  const isLost = lost !== '';
  useLayoutEffect(() => {
    if (refused !== null && !making.busy) {
      fields[refused].current?.focus();
    }
  }, [refused, making.busy]);

  /** @param {ProjectField} field @param {(typed: string) => void} take */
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
    title: tr('New project'),
    send: isLost ? tr('Send it again') : tr('Make the project'),
    making: { busy: making.busy, why: making.busy || !isLost ? making.why : lost },
    submit: () => {
      setRefused(null);
      making.make(async () => {
        const answer = await desk.make({ name, slug: slug.trim(), colour, key }, isLost);
        switch (answer.kind) {
          case 'made':
            onMade({ slug: slug.trim(), token: answer.value });
            return '';
          case 'lost':
            edit({ lost: answer.why });
            return '';
          default:
            edit({ lost: '', key: newKey() });
            setRefused(answer.field);
            return answer.why;
        }
      }).catch(broken);
    },
    close,
    children: h(Lock, {
      busy: making.busy || isLost,
      children: [
        h(Field, {
          key: 'name',
          id: 'new-project-name',
          label: tr('Name'),
          hint: tr('How everybody sees it: one line, {most} characters at most. An admin can change it at any time.', { most: LONGEST_NAME }),
          children: h('input', { class: 'input', id: 'new-project-name', autocomplete: 'off', value: name, ...typing('name', (typed) => edit({ name: typed })) }),
        }),
        h(Field, {
          key: 'slug',
          id: 'new-project-slug',
          label: tr('Slug'),
          hint: tr('What commands and addresses call it: small letters, digits and -, {most} at most. It never changes.', { most: LONGEST_SLUG }),
          children: h('input', {
            class: 'input mono',
            id: 'new-project-slug',
            required: true,
            maxLength: LONGEST_SLUG,
            autocomplete: 'off',
            autocapitalize: 'none',
            spellcheck: false,
            value: slug,
            ...typing('slug', (typed) => edit({ ownSlug: typed })),
          }),
        }),
        h(Colours, { key: 'colour', name: 'new-colour', chosen: colour, choose: (chosen) => edit({ colour: chosen }) }),
      ],
    }),
  });
}

/** @param {{ desk: NewProjectDesk, here: string, made: Made, leaving: Leaving, close: () => void }} props `here` is the slug of this project */
function GoThere({ desk, here, made, leaving, close }) {
  const making = useMaking(leaving.toBoard);
  return h(AskFirst, {
    title: tr('Open the board of {slug}?', { slug: made.slug }),
    send: tr('Open its board'),
    making,
    submit: () => { making.make(() => desk.signInAs(made.token)).catch(broken); },
    close,
    children: [
      h('p', { key: 'leaves' }, tr('This browser signs out of {here} and in to {slug}: it is in one project at a time. To come back, sign in with your token for {here}.', { here, slug: made.slug })),
      leaving.losesWords() ? h('p', { key: 'words' }, tr('What you typed in this tab and did not send is forgotten.')) : null,
    ],
  });
}

/**
 * Which dialog is open. The token of a new project is in the two that need it and goes with them.
 * @typedef {{ at: 'none' | 'form' } | { at: 'token' | 'leaving', made: Made }} Step
 */

/**
 * The part itself is there for whoever may make a project. A dialog that is open stays when they may not
 * any more: the token in it is shown nowhere else.
 * @param {{
 *   desk: NewProjectDesk,
 *   here: string,
 *   mayMake: boolean,
 *   newKey: () => string,
 *   copy: import('./secret-text.js').Copy | null,
 *   leaving: Leaving,
 * }} props
 */
export function NewProject({ desk, here, mayMake, newKey, copy, leaving }) {
  const [step, setStep] = useState(/** @type {Step} */ ({ at: 'none' }));
  const [slug, setSlug] = useState(/** @type {string | null} */ (null));
  const [draft, setDraft] = useState(() => begun(newKey()));
  const close = () => setStep({ at: 'none' });
  const startOver = () => setDraft(begun(newKey()));
  return [
    mayMake ? h(
      Part,
      { ...PART, key: 'part' },
      h('p', { key: 'made', class: 'project-meanwhile', role: 'status' }, slug !== null && step.at === 'none'
        ? tr('{slug} is made. Sign in with your token for it to work there.', { slug })
        : null),
      h('button', { type: 'button', class: 'btn', key: 'new', onClick: () => setStep({ at: 'form' }) }, tr('New project…')),
    ) : null,
    step.at === 'form' ? h(Make, {
      key: 'form',
      desk,
      draft,
      edit: (change) => setDraft((known) => ({ ...known, ...change })),
      newKey,
      onMade: (made) => {
        startOver();
        setSlug(made.slug);
        setStep({ at: 'token', made });
      },
      close: () => {
        if (draft.lost === '') {
          startOver();
        }
        close();
      },
    }) : null,
    step.at === 'token' ? h(ShownOnce, {
      key: 'token',
      title: tr('Your token for {slug}', { slug: step.made.slug }),
      secret: step.made.token,
      copy,
      close: () => setStep({ at: 'leaving', made: step.made }),
      children: h('p', {}, tr('You sign in to {slug} with it, here and on your machines. It is another one than your token for {here}.', { slug: step.made.slug, here })),
    }) : null,
    step.at === 'leaving' ? h(GoThere, { key: 'leaving', desk, here, made: step.made, leaving, close }) : null,
  ];
}
