// @ts-check
/**
 * Choosing the pull request that a run begins from: out of those the machine lists, or by its number; and
 * what is asked before the code of a fork runs or the branch of somebody else is pushed to.
 */

import { withSignsShown } from './hidden-signs.js';
import { ChoiceRows } from './kanban-choice-rows.js';
import { Field } from './kanban-form-parts.js';
import { pullNamed, shortNameOf } from './kanban-pull-names.js';
import { AskAgain, FieldError, Standing, Theirs, typedInto } from './kanban-start-parts.js';
import { NO_PULL_NAMED, markOf, pullAt, secondOf } from './kanban-start-point.js';
import { listNote } from './kanban-starts.js';
import { h, useState } from './preact.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-start-parts.js').PlaceProps} PlaceProps */
/** @typedef {import('./kanban-starts.js').OfferedPull} OfferedPull */

/** What is told of a pull request beside its title. @param {{ pull: OfferedPull }} props */
const PullFacts = ({ pull: { author, base, branch, isDraft, isFork, whyNot } }) => [
  h('small', {}, author === null ? null : [trWith('by {author}', { author: h(Theirs, { text: author }) }), ' · '], trWith('into {branch}', { branch: h(Theirs, { text: base }) }), ' · ', trWith('from {branch}', { branch: h(Theirs, { text: branch }) })),
  isDraft || isFork
    ? h('small', { class: 'choice__tags' }, isDraft ? h('span', { class: 'tag' }, tr('Draft')) : null, isDraft && isFork ? ' ' : null, isFork ? h('span', { class: 'tag tag--warn' }, tr('From a fork')) : null)
    : null,
  whyNot === null ? null : h('small', {}, withSignsShown(whyNot)),
];

/** @param {{ pull: OfferedPull }} props */
const PullTitle = ({ pull: { pr, title } }) => h('b', {}, `${shortNameOf(pr)} `, h(Theirs, { text: title }));

/**
 * One pull request by its number, for one that is not listed or while the list cannot be read.
 * @param {PlaceProps} props
 */
function TypedPull({ kanban, known: { one }, on, point, setPoint }) {
  const [isLeft, setLeft] = useState(false);
  const typed = point.typed.trim();
  const isNamed = pullNamed(typed) !== null;
  const standing = isNamed && one.sought === typed ? one.standing : 'unasked';
  const found = standing === 'told' ? one.pulls[0] : undefined;
  const isWrong = typed !== '' && !isNamed && isLeft;
  const failed = standing === 'failed' ? one.why : null;
  return h(Field, {
    id: 'kb-pull',
    label: tr('Or type its number'),
    hint: tr('Or paste its address on GitHub. {host} looks for it.', { host: on.host }),
    children: [
      h('input', {
        class: 'input mono',
        id: 'kb-pull',
        inputMode: 'text',
        autocomplete: 'off',
        autocapitalize: 'off',
        spellcheck: false,
        maxLength: 200,
        value: point.typed,
        'aria-invalid': isWrong || failed !== null ? 'true' : undefined,
        'aria-describedby': 'kb-pull-error kb-pull-hint',
        onInput: typedInto((value) => {
          setLeft(false);
          setPoint({ ...point, typed: value, agreed: null, isCopied: false });
        }),
        onChange: () => setLeft(true),
      }),
      isWrong ? h(FieldError, { id: 'kb-pull-error', why: NO_PULL_NAMED }) : null,
      failed === null ? null : h(FieldError, { id: 'kb-pull-error', why: failed, children: [' ', h(AskAgain, { again: () => kanban.starts.again('one') })] }),
      h(
        'div',
        { class: 'pull-found', role: 'status' },
        standing === 'asking' ? tr('Looking for it on {host}…', { host: on.host }) : null,
        found === undefined ? null : [h(PullTitle, { pull: found }), h(PullFacts, { pull: found })],
      ),
    ],
  });
}

/**
 * The open pull requests of the machine's repository. The chosen one stays in sight when a search does not
 * find it.
 * @param {PlaceProps & { search: string, setSearch: (search: string) => void }} props
 */
export function WhichPull({ search, setSearch, ...place }) {
  const { kanban, known, on, point, setPoint } = place;
  const { list } = known;
  const picked = point.typed.trim() === '' ? pullAt(point, known) : null;
  const isListed = list.pulls.some(({ pr }) => pr === picked?.pr);
  const rows = picked === null || isListed ? list.pulls : [picked, ...list.pulls];
  return h(
    'fieldset',
    { class: 'choices' },
    h('legend', {}, tr('Which pull request')),
    h('input', {
      type: 'search',
      class: 'input',
      'aria-label': tr('Search the pull requests'),
      placeholder: tr('Search'),
      autocomplete: 'off',
      maxLength: 200,
      value: search,
      onInput: typedInto(setSearch),
      onKeyDown: (/** @type {KeyboardEvent} */ event) => {
        // `Enter` in a field of a form sends the form; whoever searches does not start a run yet.
        if (event.key === 'Enter') {
          event.preventDefault();
        }
      },
    }),
    h(Standing, {
      look: list, asking: tr('Looking at the pull requests on {host}…', { host: on.host }), note: listNote(list), again: () => kanban.starts.again('list'),
    }),
    rows.length === 0 ? null : h('div', { class: 'choices choices--long' }, rows.map((pull) => h(
      'label',
      { class: 'choice', key: pull.pr },
      h('input', {
        type: 'radio',
        name: 'pull_choice',
        value: pull.pr,
        checked: picked?.pr === pull.pr,
        disabled: pull.whyNot !== null,
        onInput: () => setPoint({ ...point, pull, typed: '', agreed: null, isCopied: false }),
      }),
      h('span', {}, h(PullTitle, { pull }), h(PullFacts, { pull })),
    ))),
    h(TypedPull, place),
  );
}

/** @typedef {{ pull: OfferedPull, host: string, agrees: boolean, agree: (agrees: boolean) => void }} SecondProps */

/** The word of the person that the code of a fork may run, after what it can do. @param {SecondProps} props */
const ForkConsent = ({ pull: { pr, base }, host, agrees, agree }) => h(
  'fieldset',
  { class: 'choices', 'aria-describedby': 'kb-fork-says' },
  h('legend', {}, tr('The code of {pull} comes from a fork', { pull: shortNameOf(pr) })),
  h(
    'ul',
    { class: 'consent', id: 'kb-fork-says' },
    h('li', {}, tr('The checks, the preparation of the tree and the agent run this code on {host} with your rights.', { host })),
    h('li', {}, tr('It can do everything you can do there: read, change and delete your files, your home directory included, use the programs you are signed in to, and send what it finds elsewhere.')),
    h('li', {}, tr('The agent reads the title, the text and the changes of the pull request, and settings for agents among its files. Any of these can change what the agent does.')),
    h('li', {}, tr('The run pushes a branch with this code to the repository of the project. The CI there runs it with the secrets of the repository.')),
    h('li', {}, tr('The agent gets what its program signs in with, and the values of variables that the run settings give it.')),
    h('li', {}, tr('Your private files are not copied into the tree, so its preparation can fail without them.')),
    h('li', {}, trWith('Nothing is pushed to the fork. The run opens a pull request of its own into {branch}.', { branch: h(Theirs, { text: base }) })),
  ),
  h(
    'label',
    { class: 'check' },
    h('input', {
      type: 'checkbox',
      checked: agrees,
      onInput: (/** @type {Event} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLInputElement) {
          agree(currentTarget.checked);
        }
      },
    }),
    tr('I agree that the code of {pull} runs on {host}', { pull: shortNameOf(pr), host }),
  ),
);

/** Whether the run pushes to the branch of somebody else, which it does only when told to. @param {SecondProps} props */
const WhoseBranch = ({ pull: { pr, author, branch, base }, agrees, agree }) => h(ChoiceRows, {
  legend: tr('Where its work goes'),
  name: 'whose_branch',
  hint: tr('The machine refuses both while another member’s claim names that pull request or that branch.'),
  rows: [
    {
      value: 'own',
      title: tr('Open a pull request of its own'),
      says: [tr('It begins from the commit that {pull} shows, and its pull request goes into {branch} too. {pull} stays as it is.', { pull: shortNameOf(pr), branch: withSignsShown(base) })],
      out: false,
      on: !agrees,
      choose: () => agree(false),
    },
    {
      value: 'theirs',
      title: author === null ? tr('Push to its branch') : tr('Push to {author}’s branch', { author: withSignsShown(author) }),
      says: [tr('Its commits go to {branch} and appear in {pull}. It opens no other pull request.', { branch: withSignsShown(branch), pull: shortNameOf(pr) })],
      out: false,
      on: agrees,
      choose: () => agree(true),
    },
  ],
});

/** @type {Readonly<Record<'fork_code' | 'their_branch', (props: SecondProps) => Children>>} */
const SECOND = Object.freeze({ fork_code: ForkConsent, their_branch: WhoseBranch });

/** What is asked or said of the pull request chosen. @param {Omit<PlaceProps, 'kanban'>} props */
export function AboutPull({ known, on, point, setPoint }) {
  const pull = pullAt(point, known);
  if (pull === null || pull.whyNot !== null) {
    return null;
  }
  const second = secondOf(pull);
  return second === null
    ? h('p', { class: 'hint' }, trWith('The run goes on in {pull}: it pushes to {branch} and opens no other pull request.', { pull: shortNameOf(pull.pr), branch: h(Theirs, { text: pull.branch }) }))
    : h(SECOND[second], {
      key: `${second} ${markOf(pull)}`,
      pull,
      host: on.host,
      agrees: point.agreed === markOf(pull),
      agree: (agrees) => setPoint({ ...point, agreed: agrees ? markOf(pull) : null }),
    });
}
