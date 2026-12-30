// @ts-check
/**
 * How a request of the board went, read from the server's answer: what the board says once the change
 * is made, how a refusal reads, and which items a refused creation asks about.
 */

import { FULL_OF_SESSIONS } from './kanban-wishes.js';
import { LONGEST_NAME, nameSaid, sessionNameSaid } from './run-marks.js';
import { id as parseId, isRecord, list, record, text } from './shape.js';
import { tr, trList } from './translate.js';

/** @typedef {import('./kanban-requests.js').Ask} Ask */
/** @typedef {import('./kanban-requests.js').Similar} Similar */
/** @typedef {import('./kanban-requests.js').Subject} Subject */
/** @typedef {import('./kanban-filled.js').Filled} Filled */
/** The short name of an item by its id, as a form says it. @typedef {(id: string) => string} NameOf */

/** What a person reads when the page itself failed. */
export const BROKEN = tr('Something went wrong here. Reload the page and look at the board.');

/** What a person reads when they are not signed in any more. */
export const SESSION_ENDED = tr('Your session ended.');

/**
 * Whether a change of stage moved nothing: the answer names the same stage twice when the item was not
 * where the board showed it. No other answer names one.
 * @param {unknown} body the server's answer
 */
export const isUnmoved = (body) => isRecord(body) && body.from !== undefined && body.from === body.to;

/**
 * What a change of stage says.
 * @param {(label: string) => string} moved
 * @returns {(subject: Subject, body: Record<string, unknown>) => string}
 */
const staged = (moved) => ({ label }, body) => (isUnmoved(body)
  ? tr('Nothing changed: somebody moved {label} meanwhile.', { label })
  : moved(label));

/**
 * What is said of the issue a change opened in the tracker, after the rest; nothing when it opened
 * none.
 * @param {unknown} issue
 * @returns {string}
 */
const issued = (issue) => {
  if (issue === undefined) {
    return '';
  }
  return ` ${isRecord(issue) ? tr('Its issue is {ref}.', { ref: String(issue.ref) }) : tr('Its issue in the tracker is being opened.')}`;
};

/**
 * What is said of the labels an item that was found was asked to have and has not, after the rest.
 * @param {readonly string[]} asked
 * @param {unknown} labels those it has
 * @returns {string}
 */
const withoutLabels = (asked, labels) => {
  const missing = asked.filter((name) => !list(text)(labels, '$.labels').includes(name));
  if (missing.length === 0) {
    return '';
  }
  const names = trList(missing);
  return ` ${missing.length === 1 ? tr('It did not get the label {names}.', { names }) : tr('It did not get the labels {names}.', { names })}`;
};

/**
 * What is said of the areas a claim waits for, after the rest, by who holds them.
 * @param {unknown} pending
 * @returns {string}
 */
const awaited = (pending) => {
  /** @type {Map<string, string[]>} */
  const byHolder = new Map();
  for (const { area, holder } of list(record)(pending ?? [], '$.pending')) {
    byHolder.set(String(holder), [...(byHolder.get(String(holder)) ?? []), String(area)]);
  }
  const waits = Array.from(byHolder, ([holder, areas]) => tr('{areas} from {holder}', { areas: trList(areas), holder }));
  return waits.length === 0 ? '' : ` ${tr('It waits for {areas}.', { areas: waits.join(', ') })}`;
};

/** The machine that was asked to do something. @param {unknown} order @returns {string} */
const hostOf = (order) => text(record(order, '$.order').host, '$.order.host');

/** What is said of words that were taken back and were not for the agent alone, by what they were for. @type {Readonly<Record<string, string>>} */
const TAKEN_BACK = Object.freeze({
  reviewer: tr('Taken back. No reviewer looks at it.'),
  back: tr('Taken back. The run does not go back.'),
});

/**
 * What the board says once a change is made.
 * @type {Readonly<{ [A in Ask]: (subject: Subject, body: Record<string, unknown>, filled: Filled, nameOf: NameOf) => string }>}
 */
const SAID = Object.freeze({
  new: (_, body, filled, nameOf) => {
    const { title } = record(body.item, '$.item');
    const asked = filled.text('parent');
    if (body.created === true) {
      const created = asked === ''
        ? tr('“{title}” is created.', { title: String(title) })
        : tr('“{title}” is created as part of {parent}.', { title: String(title), parent: nameOf(asked) });
      return `${created}${issued(body.issue)}`;
    }
    const found = asked === '' || String(body.parent) === asked
      ? tr('“{title}” was there already, so nothing was created.', { title: String(title) })
      : tr('“{title}” was there already, so nothing was created, and it is not part of {parent}.', { title: String(title), parent: nameOf(asked) });
    return `${found}${withoutLabels(filled.all('label'), body.labels)}`;
  },
  edit: () => tr('Saved.'),
  note: () => tr('Comment added.'),
  'edit-note': () => tr('Saved.'),
  'delete-note': (_, body) => (body.removed === false ? tr('The comment was gone already.') : tr('The comment is deleted.')),
  react: () => '',
  'remove-file': (_, body) => (body.removed === false ? tr('The file was gone already.') : tr('The file is removed.')),
  follow: ({ label }) => tr('You follow {label}. What others do to it is in your News.', { label }),
  unfollow: ({ label }) => tr('You do not follow {label} any more.', { label }),
  label: () => '',
  'make-label': () => '',
  claim: ({ label }, body) => (body.order === undefined
    ? `${tr('You hold {label}.', { label })}${awaited(body.pending)}${issued(body.issue)}`
    : tr('{host} starts {label}.', { host: hostOf(body.order), label })),
  stop: ({ label }, body) => tr('{host} stops the run of {label}.', { host: hostOf(body.order), label }),
  resume: ({ label }, body) => tr('{host} goes on with {label}.', { host: hostOf(body.order), label }),
  'bring-in-base': ({ label }, body) => tr('{host} brings the base into the branch of {label}.', { host: hostOf(body.order), label }),
  publish: ({ label }, body) => tr('{host} checks what the run of {label} left, and then publishes it.', { host: hostOf(body.order), label }),
  retarget: ({ label }, body, filled) => tr('{host} takes the pull request of {label} to {base}.', { host: hostOf(body.order), label, base: filled.text('base') }),
  'go-on-from': ({ label }, body) => tr('{host} checks the new commits of {label}, and the run goes on from them.', { host: hostOf(body.order), label }),
  withdraw: () => tr('The request is cleared.'),
  tell: () => '',
  untell: (_, __, filled) => TAKEN_BACK[filled.text('to')] ?? tr('Taken back. The agent did not hear it.'),
  remark: () => tr('Your remarks wait for the agent now.'),
  'ask-review': () => '',
  'go-back': () => '',
  'name-run': (_, __, filled) => nameSaid(filled.text('name')),
  'name-session': (_, __, filled) => sessionNameSaid(filled.text('name')),
  'note-run': (_, __, filled) => (filled.text('text') === '' ? tr('Your note is gone.') : tr('Your note is saved.')),
  hold: ({ label }, body) => (body.blocked_by === undefined
    ? tr('{label} is on hold.', { label })
    : tr('{label} waits until that item is done.', { label })),
  lift: ({ label }) => tr('The hold of {label} is lifted.', { label }),
  release: ({ label }) => tr('{label} is free.', { label }),
  reorder: ({ label }, body, filled, nameOf) => {
    if (body.moved === false) {
      return tr('{label} was there already.', { label });
    }
    const [side = '', other] = filled.text('place').split(':');
    if (other === undefined) {
      return tr('{label} moved in the queue.', { label });
    }
    return side === 'before'
      ? tr('{label} is now before {other} in the queue.', { label, other: nameOf(other) })
      : tr('{label} is now after {other} in the queue.', { label, other: nameOf(other) });
  },
  'to-qa': staged((label) => tr('{label} is in QA.', { label })),
  'from-qa': staged((label) => tr('{label} is in Working again.', { label })),
  'to-work': staged((label) => tr('{label} is in Working again.', { label })),
  drop: ({ label }) => tr('{label} is dropped.', { label }),
  'part-of': ({ label }, _, filled, nameOf) => tr('{label} is part of {parent}.', { label, parent: nameOf(filled.text('item')) }),
  apart: ({ label }, { changes }, filled, nameOf) => (list(record)(changes, '$.changes').length === 0
    ? tr('{label} was not part of {parent} any more.', { label, parent: nameOf(filled.text('parent')) })
    : tr('{label} is taken out.', { label })),
  wait: ({ label }, body, filled, nameOf) => (body.changed === false
    ? tr('{label} waited for {other} already.', { label, other: nameOf(filled.text('item')) })
    : tr('{label} waits for {other}.', { label, other: nameOf(filled.text('item')) })),
  'wait-no-more': ({ label }, body, filled, nameOf) => (body.changed === false
    ? tr('{label} did not wait for {other} any more.', { label, other: nameOf(filled.text('item')) })
    : tr('{label} does not wait for {other} any more.', { label, other: nameOf(filled.text('item')) })),
  link: ({ id, label }, { dropped, existing }, filled, nameOf) => {
    const other = nameOf(filled.text('item'));
    if (typeof dropped === 'number') {
      const [closed, kept] = dropped === id ? [label, other] : [other, label];
      return tr('{closed} is closed: it is the same work as {kept}.', { closed, kept });
    }
    return existing === true ? tr('{label} and {other} were linked so already.', { label, other }) : tr('{label} and {other} are linked.', { label, other });
  },
  'record-pr': ({ label }) => tr('The pull request of {label} is recorded.', { label }),
  'drop-pr': ({ label }, _, filled) => tr('{pull} is no longer recorded for {label}.', { pull: filled.text('pr'), label }),
  write: (_, __, filled) => tr('Sent to {name}. The answer comes to your Inbox.', { name: filled.text('to') }),
  unlink: (_, body) => (body.removed === false ? tr('The link was gone already.') : tr('The link is taken back.')),
});

/**
 * What the board says once a change is made.
 * @param {Ask} ask
 * @param {Subject} subject
 * @param {unknown} body the server's answer
 * @param {Filled} filled what the form was filled with
 * @param {NameOf} nameOf
 * @returns {string}
 */
export const saidOf = (ask, subject, body, filled, nameOf) => SAID[ask](subject, isRecord(body) ? body : {}, filled, nameOf);

/**
 * What a person reads when a request got no answer, where looking at the board is not the way on.
 * @type {Readonly<Partial<Record<Ask, string>>>}
 */
const UNSEEN = Object.freeze({
  new: tr('No answer came, so it may or may not be created. Send it again as it is: nothing is created twice.'),
  note: tr('No answer came, so the comment may or may not be there. Send it again as it is: it is added once.'),
  tell: tr('No answer came, so the agent may or may not be told. Send it again as it is: it is told once.'),
  remark: tr('No answer came, so the agent may or may not have them. Send them again as they are: it is told once.'),
  'ask-review': tr('No answer came, so your request may or may not be there. Send it again as it is: it is made once.'),
  'go-back': tr('No answer came, so your request may or may not be there. Send it again as it is: it is made once.'),
  write: tr('No answer came, so the message may or may not be sent. Send it again as it is: it is sent once.'),
});

/** What a person reads when a request got no answer and is not known again when it is sent once more. */
export const LOOK_FIRST = tr('No answer came, so this may or may not be done. Look at the board before you send it again.');

/**
 * What a person reads when a request got no answer.
 * @param {Ask} ask
 * @returns {string}
 */
export const unansweredText = (ask) => UNSEEN[ask] ?? LOOK_FIRST;

/**
 * The item an answer to a creation names.
 * @param {unknown} body
 * @returns {number}
 */
export const createdItem = (body) => parseId(record(record(body, '$').item, '$.item').id, '$.item.id');

/**
 * The files a refusal names as gone from the server, by its code: those of a comment, and the pictures of
 * words to an agent.
 * @type {Readonly<Record<string, (details: Readonly<Record<string, unknown>>) => readonly string[]>>}
 */
const GONE = Object.freeze({
  file_gone: ({ files }) => list(parseId)(files ?? [], '$.files').map(String),
  picture_gone: ({ pictures }) => list(text)(pictures ?? [], '$.pictures'),
});

/**
 * The files that a refused form named and the server does not keep for it any more, by the names it knew
 * them by; none for any other refusal.
 * @param {{ code: string, details: Readonly<Record<string, unknown>> }} refusal
 * @returns {readonly string[]}
 */
export const goneIn = ({ code, details }) => (Object.hasOwn(GONE, code) ? GONE[code]?.(details) ?? [] : []);

/**
 * What a person reads when the page has not all of the gone pictures either, so that these cannot go again.
 * @param {number} lacking how many it has not
 */
export const lackingText = (lacking) => (lacking === 1
  ? tr('The server does not have a picture of these words any more, so it is out of the form. Add it again, or send the words without it.')
  : tr('The server does not have {lacking} pictures of these words any more, so they are out of the form. Add them again, or send the words without them.', { lacking }));

/** What a person reads when the description they changed is not the one they began from any more. */
export const DESCRIBED_MEANWHILE = tr('The description was changed after you began. Read what it says now, then save again.');

/** The refusal of a start whose item says something else than the person who asked read. */
export const ITEM_CHANGED = 'run_item_changed';

/**
 * The refusals the board words itself, by code; any other reads as the server words it, and so does
 * one these words do not fit.
 * @type {Readonly<Record<string, (details: Readonly<Record<string, unknown>>) => string | undefined>>}
 */
const REFUSALS = Object.freeze({
  form_expired: () => tr('This page is too old to change anything. Reload it and try again.'),
  similar_items_need_answers: () => tr('Open items look like this one. Say how it relates to each.'),
  area_held: ({ area, holder, waiting }) => (waiting === true
    ? undefined
    : tr('{handle} holds {area}. Leave it out, or ask them to give it up.', { handle: String(holder), area: String(area) })),
  held: (details) => tr('{handle} claimed it a moment ago.', { handle: String(details.holder) }),
  [ITEM_CHANGED]: () => tr('Somebody changed the item after this form was opened. Read what it says now, then ask again.'),
  file_gone: (details) => (goneIn({ code: 'file_gone', details }).length > 1
    ? tr('The server does not have some of the files any more. Send the comment again, and they go with it.')
    : tr('The server does not have one of the files any more. Send the comment again, and the file goes with it.')),
  picture_gone: (details) => (goneIn({ code: 'picture_gone', details }).length > 1
    ? tr('The server does not have some of the pictures any more. Send the words again, and they go with them.')
    : tr('The server does not have one of the pictures any more. Send the words again, and the picture goes with them.')),
  run_words_not_understood: () => tr('The yw that runs this has not said that it can do what you ask for. Wait until its agent works, update yw there, or send this without asking for that.'),
  too_many_sessions: () => tr('{full}. Send this to go on in the same session.', { full: FULL_OF_SESSIONS }),
  run_not_waiting: () => tr('The pull request does not wait for you now, so nothing was asked for.'),
  run_turn_unknown: () => tr('The run does not name this place any more. Choose a later one.'),
  run_files_moved: () => tr('Work of others came into the branch since, or its base was written anew. Send this without the files.'),
  note_edited_meanwhile: () => tr('This comment was changed after you began. Read what it says now, then save again.'),
  item_edited_meanwhile: () => DESCRIBED_MEANWHILE,
  run_session_unknown: () => tr('This run does not have this session any more, so it got no name.'),
  invalid_request: ({ field }) => (field === 'session_names' ? tr('A name is one line of {LONGEST_NAME} characters at most, with no invisible ones.', { LONGEST_NAME }) : undefined),
  project_moved: () => tr('This project moved to another server. Here it can only be read.'),
  project_ends: () => tr('This project is to be deleted. Until then it can only be read.'),
});

/**
 * How a refusal reads. An issue that was opened for the item before the refusal is named: people see
 * it in the tracker all the same.
 * @param {{ code: string, message: string, details: Readonly<Record<string, unknown>> }} refusal
 * @returns {string}
 */
export const refusalText = ({ code, message, details }) => {
  const words = Object.hasOwn(REFUSALS, code) ? REFUSALS[code]?.(details) : undefined;
  return words === undefined ? message : `${words}${issued(details.issue)}`;
};

/**
 * The open items a refused creation asks about; none for any other refusal.
 * @param {Readonly<Record<string, unknown>>} details the refusal's details
 * @returns {readonly Similar[]}
 */
export const similarIn = (details) => (details.similar === undefined
  ? []
  : list((value, path) => {
    const raw = record(value, path);
    return { id: parseId(raw.id, `${path}.id`), title: text(raw.title, `${path}.title`) };
  })(details.similar, '$.similar'));

/**
 * The items a creation is asked about after a refusal: those it was asked about before, whose answers
 * go with it again, and those the refusal names on top.
 * @param {readonly Similar[]} before
 * @param {readonly Similar[]} more
 * @returns {readonly Similar[]}
 */
export const askedAbout = (before, more) => [...before, ...more.filter(({ id }) => before.every((one) => one.id !== id))];
