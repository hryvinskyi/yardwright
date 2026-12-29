// @ts-check
/** Who works in the runs of a machine: its usual two agents, and the profiles that name others. */

import { UNKNOWN_PROGRAM } from './machine-setup.js';
import { Group, Notes, PickSpot, TextSpot, idAt, told } from './machine-setup-fields.js';
import {
  ROLES, begunAgent, effortsOf, inProgram, limitOf, typedWith, withCopyOf, withNewProfile, withProfile, withoutProfile,
} from './machine-setup-form.js';
import { UNKNOWN, agentSaid, goneSaid, staySaid, toolsSaid } from './machine-setup-words.js';
import { isFocusLost } from './focus-lost.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./machine-setup-fields.js').Filling} Filling */
/** @typedef {import('./machine-setup-form.js').Role} Role */
/** @typedef {import('./machine-setup-form.js').TypedProfile} TypedProfile */
/** @typedef {import('./machine-setup.js').FileAgent} FileAgent */

/** The most profiles a machine names. */
const MOST = 20;

/** @type {Readonly<Record<Role, { does: string, usual: string, another: string }>>} */
const WORDS = Object.freeze({
  implementer: { does: 'Work', usual: 'The first one installed', another: 'Another agent does the work' },
  reviewer: { does: 'Review', usual: 'Another one installed', another: 'Another agent reviews it' },
});

/** What an agent has that names no model, or not how much it reasons: what its program is set to. */
const OWN = 'Its default';

/** What is said of the time limit an agent works by, by whose it is. */
const LIMITS = Object.freeze({
  its: 'Its time limit is set in the file and stays.',
  usual: 'It gets the time limit that the file sets for the usual one.',
});

/**
 * The three words that name an agent.
 * @param {{
 *   filling: Filling,
 *   place: string,
 *   agent: FileAgent,
 *   none: string,
 *   usual?: string,
 *   limit: keyof typeof LIMITS | null,
 *   tools: string | null,
 *   type: (agent: FileAgent) => void,
 * }} props `none` words an agent that names no program, `usual` is the program it has then, `limit` is
 *   whose time limit it works by, and `tools` is what is said of its variables and tool servers
 */
const AgentFields = ({ filling, place, agent, none, usual, limit, tools, type }) => {
  const { programs } = filling.form.standing;
  return [
    h(
      'div',
      { class: 'setup__agent', key: 'fields' },
      h(PickSpot, {
        filling,
        place: `${place}.program`,
        label: 'Program',
        value: agent.program,
        options: [{ value: '', label: none }, ...programs.map(({ id, name }) => ({ value: id, label: name }))],
        lost: (value) => (value === UNKNOWN_PROGRAM ? UNKNOWN : value),
        pick: (program) => type(inProgram(agent, program, programs, usual)),
      }),
      h(TextSpot, { filling, place: `${place}.model`, label: 'Model', value: agent.model, placeholder: OWN, type: (model) => type({ ...agent, model }) }),
      h(PickSpot, {
        filling,
        place: `${place}.effort`,
        label: 'Reasoning',
        value: agent.effort,
        options: [{ value: '', label: OWN }, ...effortsOf(programs, agent.program, usual).map((level) => ({ value: level, label: level }))],
        pick: (effort) => type({ ...agent, effort }),
      }),
    ),
    limit === null ? null : h('p', { class: 'hint', key: 'timed' }, LIMITS[limit]),
    tools === null ? null : h('p', { class: 'hint', key: 'tools' }, tools),
    h(Notes, { filling, place, key: 'notes' }),
  ];
};

/** One of the two usual agents. @param {{ filling: Filling, role: Role }} props */
const UsualAgent = ({ filling, role }) => {
  const { form: { typed, standing }, type } = filling;
  return h(
    'div',
    { class: 'setup__role', role: 'group', 'aria-label': WORDS[role].does, 'aria-describedby': told(filling, role)['aria-describedby'] },
    h('p', { class: 'setup__does' }, WORDS[role].does),
    h(AgentFields, {
      filling,
      place: role,
      agent: typed[role],
      none: WORDS[role].usual,
      limit: standing.setup[role].isTimed ? 'its' : null,
      tools: staySaid(standing.setup[role]),
      type: (agent) => type((now) => typedWith(now, { [role]: agent })),
    }),
  );
};

/** What a profile gives a role. @param {{ filling: Filling, profile: TypedProfile, role: Role }} props */
const ProfileRole = ({ filling, profile, role }) => {
  const { form: { typed, standing: { setup } }, type } = filling;
  const agent = profile[role];
  const place = `${profile.key}.${role}`;
  const tools = toolsSaid(profile, role, setup);
  return h(
    'div',
    { class: 'setup__role', role: 'group', 'aria-label': WORDS[role].does },
    h(
      'label',
      { class: 'check' },
      h('input', {
        ...told(filling, place),
        type: 'checkbox',
        checked: agent !== null,
        onInput: (/** @type {Event} */ { currentTarget }) => {
          if (currentTarget instanceof HTMLInputElement) {
            const { checked } = currentTarget;
            type((now) => withProfile(now, profile.key, { [role]: checked ? begunAgent(profile, role, setup) : null }));
          }
        },
      }),
      WORDS[role].another,
    ),
    agent === null ? [
      tools === null ? null : h('p', { class: 'hint', key: 'tools' }, tools),
      h(Notes, { filling, place, key: 'notes' }),
    ] : h(AgentFields, {
      filling,
      place,
      agent,
      none: 'The usual one',
      usual: typed[role].program,
      limit: limitOf(profile, role, setup),
      tools,
      type: (next) => type((now) => withProfile(now, profile.key, { [role]: next })),
    }),
  );
};

/** Whether something is said at a place of the profile. @param {Filling} filling @param {string} key */
const isMarked = ({ says, refused }, key) => [...says.keys(), refused?.place ?? ''].some((place) => place === key || place.startsWith(`${key}.`));

/**
 * A profile, which the person folds and unfolds. It unfolds by itself once something is said in it, and
 * never folds so: the person may be typing there.
 * @param {{ filling: Filling, profile: TypedProfile, isNew: boolean, copy: (() => void) | null, drop: () => void }} props
 *   `isNew` is whether the person began it here, and `copy` is none where there is no room for another
 */
function Profile({ filling, profile, isNew, copy, drop }) {
  const { key, name } = profile;
  const { form: { standing }, refused } = filling;
  const { programs } = standing;
  const [isOpen, setOpen] = useState(isNew);
  useLayoutEffect(() => {
    if (isMarked(filling, key)) {
      setOpen(true);
    }
  }, [standing, refused]);
  const called = name.trim() === '' ? 'the new profile' : name;
  return h(
    'details',
    {
      class: 'setup__profile',
      open: isOpen,
      onToggle: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLDetailsElement) {
          setOpen(currentTarget.open);
        }
      },
    },
    h(
      'summary',
      { id: idAt(filling, key) },
      h(
        'span',
        { class: 'setup__line' },
        h('b', {}, name.trim() === '' ? 'A new profile' : name),
        ROLES.map((role) => (profile[role] === null ? null : h('span', { key: role }, `${WORDS[role].does}: ${agentSaid(profile[role], programs)}`))),
      ),
    ),
    h(
      'div',
      { class: 'setup__inside' },
      h(TextSpot, {
        filling,
        place: `${key}.name`,
        label: 'Name',
        hint: 'Small letters, digits, - and _.',
        value: name,
        type: (next) => filling.type((now) => withProfile(now, key, { name: next })),
      }),
      ROLES.map((role) => h(ProfileRole, { filling, profile, role, key: role })),
      h(Notes, { filling, place: key }),
      h(
        'div',
        { class: 'acts' },
        h('button', { type: 'button', class: 'btn btn--small', 'aria-label': `Copy ${called}`, disabled: copy === null, onClick: copy ?? undefined }, 'Copy'),
        h('button', { type: 'button', class: 'btn btn--small', 'aria-label': `Delete ${called}`, onClick: drop }, 'Delete'),
      ),
    ),
  );
}

/** @param {{ filling: Filling }} props */
function ProfileList({ filling }) {
  const { typed, standing: { setup } } = filling.form;
  const { profiles } = typed;
  const [begun, setBegun] = useState(/** @type {readonly string[]} */ ([]));
  const add = useRef(/** @type {HTMLButtonElement | null} */ (null));
  /** The profile whose name the person goes on with, or that another one was deleted. @type {{ current: string | null }} */
  const next = useRef(/** @type {string | null} */ (null));
  const isFull = profiles.length >= MOST;
  useLayoutEffect(() => {
    if (next.current === null) {
      return;
    }
    const to = document.getElementById(next.current);
    next.current = null;
    if (to !== null) {
      to.focus();
    } else if (isFocusLost()) {
      add.current?.focus();
    }
  });
  /** Takes what was typed with one profile more, which the person names next. @param {import('./machine-setup-form.js').Typed} then */
  const begin = (then) => {
    const added = then.profiles.find(({ key }) => !profiles.some((one) => one.key === key));
    if (added !== undefined) {
      next.current = idAt(filling, `${added.key}.name`);
      setBegun((all) => [...all, added.key]);
    }
    filling.type(() => then);
  };
  return h(
    Group,
    { title: 'Profiles' },
    h('p', { class: 'hint' }, 'Other agents that a run can be started with. The form that starts a run offers them by their names.'),
    profiles.length === 0 ? null : h('div', { class: 'setup__profiles' }, profiles.map((profile, index) => h(Profile, {
      key: profile.key,
      filling,
      profile,
      isNew: begun.includes(profile.key),
      copy: isFull ? null : () => begin(withCopyOf(typed, profile.key)),
      drop: () => {
        next.current = idAt(filling, (profiles[index + 1] ?? profiles[index - 1])?.key ?? '');
        filling.type((now) => withoutProfile(now, profile.key));
      },
    }))),
    h('p', { class: 'form-stops', role: 'status' }, goneSaid(typed, setup).join(' ')),
    h(Notes, { filling, place: 'profiles' }),
    h('div', { class: 'acts' }, h('button', { type: 'button', class: 'btn btn--small', ref: add, disabled: isFull, onClick: () => begin(withNewProfile(typed, setup)) }, 'Add a profile')),
    isFull ? h('p', { class: 'hint' }, `A machine names ${MOST} at most.`) : null,
  );
}

/** Who works in the runs. @param {{ filling: Filling }} props */
export const Agents = ({ filling }) => [
  h(
    Group,
    { title: 'Agents', key: 'agents' },
    h('p', { class: 'hint' }, 'Who does the work of a run that names no profile, and who reviews it.'),
    ROLES.map((role) => h(UsualAgent, { filling, role, key: role })),
  ),
  h(ProfileList, { filling, key: 'profiles' }),
];
