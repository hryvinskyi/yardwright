// @ts-check
/**
 * What a person can ask for on the board, and the change each filled form makes. Pure, so every form
 * is proven without a page.
 */

import { backSent } from './kanban-back.js';
import { formValues, touched } from './kanban-filled.js';
import { reviewSent } from './kanban-review-request.js';
import { startSent } from './kanban-start-sent.js';
import { wishSent } from './kanban-tell-wish.js';
import { marksPath } from './run-marks.js';

/**
 * `part-of` and `apart` say what an item is part of and that it is no longer; `wait` and `wait-no-more`
 * what it waits for; `link` and `unlink` how it relates to another; `edit-note`, `delete-note` and
 * `react` are about one comment; `remove-file` about one file, of the item or of a comment; `follow` and
 * `unfollow` begin and end the news of an item; `label` puts a label on it or takes it off, and
 * `make-label` keeps a new one for the project; `tell` and `untell` say something to the agent of a run
 * and take it back, `remark` says what a person remarked on the lines it changed, `ask-review` has a
 * reviewer look at its pull request, and `go-back` has it go on from an earlier place; `name-run`,
 * `name-session` and `note-run` are what the viewer keeps of a run of theirs.
 * @typedef {import('./kanban-moves.js').Request | 'new' | 'edit' | 'note' | 'edit-note' | 'delete-note' | 'react' | 'remove-file' | 'withdraw'
 *   | 'follow' | 'unfollow' | 'label' | 'make-label' | 'tell' | 'untell' | 'remark' | 'ask-review' | 'go-back' | 'name-run' | 'name-session' | 'note-run'
 *   | 'part-of' | 'apart' | 'wait' | 'wait-no-more' | 'link' | 'unlink' | 'drop-pr'} Ask
 */

/**
 * The item a request is about.
 * @typedef {object} Subject
 * @property {number} id
 * @property {string} label its short name
 * @property {import('./kanban-item.js').Fields} [fields] for an edit, its fields as the form was opened
 *   with them
 * @property {string} [summaryBegunFrom] for an edit, the description its person began from or read since, as
 *   it is stored: trimmed as a form's words are, one that begins with a mark only the browser takes for a
 *   blank would never be the stored one again. `''` when the item had none; the one in `fields` when it is
 *   not named.
 */

/** An open item that looks like the one being created. @typedef {{ id: number, title: string }} Similar */

/** @typedef {import('./kanban-filled.js').Filled} Filled */
/**
 * A change, and whether it makes something new: sent twice, it would be made twice, but for a key
 * that names the sending.
 * @typedef {import('./kanban-gateway.js').Change & { makes?: true }} Change
 */

/** The start of the name of the field that answers how an item relates to a similar one. */
export const ANSWER = 'answer-';

/** The most a description holds, as a field counts it: never more than the server takes. */
export const LONGEST_DESCRIPTION = 8000;

/**
 * The optional fields of an item, by their name in a form and in a request, that hold a value.
 * @param {Filled} filled
 * @returns {Record<string, string>}
 */
const named = (filled) => Object.fromEntries(
  ['severity', 'module', 'environment', 'work_type', 'repo'].flatMap((name) => {
    const value = filled.text(name);
    return value === '' ? [] : [[name, value]];
  }),
);

/**
 * How an item relates to each similar one, as the form's answers say.
 * @param {readonly (readonly [string, string])[]} pairs the similar items' ids and the answers
 * @returns {Record<string, unknown>}
 */
const answered = (pairs) => (pairs.length === 0
  ? {}
  : { answers: pairs.map(([item, kind]) => ({ item: Number(item), kind })) });

/**
 * A place in the queue as a form names it: `top`, `bottom`, `before:12` or `after:12`.
 * @param {string} place
 * @returns {Record<string, unknown>}
 */
function placed(place) {
  const [side = '', item] = place.split(':');
  return { [side]: item === undefined ? true : Number(item) };
}

/**
 * What a hold waits for, by the kind the form names.
 * @type {Readonly<Record<string, (filled: Filled) => Record<string, unknown>>>}
 */
const WAITS = Object.freeze({
  needs_person: () => ({ kind: 'needs_person' }),
  until_item: (filled) => ({
    kind: 'until_item',
    item: Number(filled.text('item')),
    reaches: filled.text('reaches'),
  }),
});

/**
 * How a request writes the fields of an edit that are always set; an optional one emptied is cleared.
 * @type {Readonly<Record<string, (value: string) => unknown>>}
 */
const WRITTEN = Object.freeze({
  title: String,
  summary: String,
  priority: Number,
});

/**
 * The fields of an edit that changed, as a request writes them.
 * @param {Filled} filled
 * @param {import('./kanban-item.js').Fields} was the fields the form was opened with
 * @returns {Record<string, unknown>}
 */
const edited = (filled, was) => Object.fromEntries(
  touched(Object.keys(formValues(was)).map((name) => /** @type {const} */ ([name, filled.text(name)])), was)
    .map(([name, value]) => [name, Object.hasOwn(WRITTEN, name) ? WRITTEN[name]?.(value) : value || null]),
);

/**
 * @param {Subject} subject
 * @param {string} stage
 * @param {readonly string[]} from the stages it may move from: at another, somebody moved it meanwhile
 * @param {Filled} filled
 * @returns {Change}
 */
const toStage = ({ id }, stage, from, filled) => ({
  method: 'POST',
  path: `/items/${id}/stage`,
  body: { stage, reason: filled.text('reason'), only_from: from },
});

/**
 * A pull request by its name, `acme/widgets#73`, also when its link was given.
 * @param {string} typed
 * @returns {string}
 */
const pullNamed = (typed) => typed.replace(/^https?:\/\/[^/]+\/(.+?)(?:\/-)?\/(?:pull|pulls|merge_requests)\/(\d+).*$/, '$1#$2');

/**
 * A field a request holds only when it was filled.
 * @param {Filled} filled
 * @param {string} name
 * @returns {Record<string, string>}
 */
const given = (filled, name) => (filled.text(name) === '' ? {} : { [name]: filled.text(name) });

/**
 * The claim of an item, by who works on it. For the person's agents a machine of theirs is asked to
 * start a run, which claims the item itself, with the areas it names and those added, and works from
 * the place, with the agents and by the pipeline the person named, if any; the request names what the
 * item said to the person.
 * @type {Readonly<Record<import('./kanban-start-choice.js').Who, (subject: Subject, filled: Filled) => Change>>}
 */
const CLAIMED_FOR = Object.freeze({
  agents: ({ id }, filled) => ({
    method: 'POST',
    path: '/run-orders',
    body: {
      kind: 'start',
      item: id,
      areas: filled.all('area'),
      listener: filled.text('listener'),
      seen: filled.text('seen'),
      ...startSent(filled),
      ...given(filled, 'profile'),
      ...given(filled, 'pipeline'),
    },
  }),
  me: ({ id }, filled) => ({ method: 'POST', path: `/items/${id}/claim`, body: { areas: filled.all('area') } }),
});

/**
 * What is asked of the machine of a run; nothing without the run.
 * @param {import('./kanban-run-ask.js').RunAsking} kind
 * @returns {(subject: Subject, filled: Filled) => Change | null}
 */
const ofRun = (kind) => (_, filled) => (filled.text('run') === ''
  ? null
  : { method: 'POST', path: '/run-orders', body: { kind, run: filled.text('run') } });

/** Another target for the pull request of a run; `moved` when it goes there on GitHub already. @param {Subject} _ @param {Filled} filled @returns {Change | null} */
const retargeted = (_, filled) => (filled.text('run') === '' || filled.text('base') === ''
  ? null
  : {
    method: 'POST',
    path: '/run-orders',
    body: { kind: 'retarget', run: filled.text('run'), base: filled.text('base'), ...(filled.text('moved') === '' ? {} : { moved: true }) },
  });

/** Going on from the commit of others that the person saw. @param {Subject} _ @param {Filled} filled @returns {Change | null} */
const goneOnFrom = (_, filled) => (filled.text('run') === '' || filled.text('head') === ''
  ? null
  : { method: 'POST', path: '/run-orders', body: { kind: 'go_on_from', run: filled.text('run'), head: filled.text('head') } });

/** Where the words that wait for a run are kept. @param {Filled} filled */
const wordsPath = (filled) => `/runs/${filled.text('run')}/words`;

/**
 * What is said to the agent of a run, in place of the words that wait when they are named.
 * @param {Subject} _
 * @param {Filled} filled
 * @returns {Change}
 */
const saidToRun = (_, filled) => ({
  method: 'PUT',
  path: wordsPath(filled),
  body: { text: filled.text('text'), ...given(filled, 'instead_of') },
});

/**
 * What the viewer keeps of a run of theirs; nothing without the run.
 * @param {'name' | 'note'} mark
 * @param {string} field the field of the form that holds it
 * @returns {(subject: Subject, filled: Filled) => Change | null}
 */
const keptOfRun = (mark, field) => (_, filled) => (filled.text('run') === ''
  ? null
  : { method: 'PATCH', path: marksPath(filled.text('run')), body: { [mark]: filled.text(field) } });

/**
 * The change each request makes; `null` when the form changes nothing.
 * @type {Readonly<{ [A in Ask]: (subject: Subject, filled: Filled, similar: readonly Similar[]) => Change | null }>}
 */
const CHANGES = Object.freeze({
  new: (_, filled, similar) => ({
    makes: true,
    method: 'POST',
    path: '/items',
    body: {
      title: filled.text('title'),
      summary: filled.text('summary'),
      priority: Number(filled.text('priority')),
      ...named(filled),
      ...(filled.all('label').length === 0 ? {} : { labels: filled.all('label') }),
      ...(filled.text('parent') === '' ? {} : { parent: Number(filled.text('parent')) }),
      ...(filled.text('publish') === '' ? {} : { publish: true }),
      ...answered(similar.map((item) => [String(item.id), filled.text(`${ANSWER}${item.id}`)])),
    },
  }),
  edit: ({ id, fields, summaryBegunFrom = fields?.summary ?? '' }, filled) => {
    const changes = fields === undefined ? {} : edited(filled, { ...fields, summary: summaryBegunFrom });
    return Object.keys(changes).length === 0
      ? null
      : {
        method: 'PATCH',
        path: `/items/${id}`,
        body: {
          ...changes,
          ...('summary' in changes ? { only_from_summary: summaryBegunFrom } : {}),
          reason: filled.text('reason'),
        },
      };
  },
  note: ({ id }, filled) => ({
    makes: true,
    method: 'POST',
    path: `/items/${id}/notes`,
    body: {
      text: filled.text('text'),
      ...(filled.text('publish') === '' ? {} : { publish: true }),
      ...(filled.all('file').length === 0 ? {} : { files: filled.all('file').map(Number) }),
    },
  }),
  'edit-note': ({ id }, filled) => ({
    method: 'PATCH',
    path: `/items/${id}/notes/${filled.text('note')}`,
    body: { text: filled.text('text'), only_from: filled.text('only_from') },
  }),
  'delete-note': ({ id }, filled) => (filled.text('note') === ''
    ? null
    : { method: 'DELETE', path: `/items/${id}/notes/${filled.text('note')}` }),
  'remove-file': ({ id }, filled) => (filled.text('file') === ''
    ? null
    : { method: 'DELETE', path: `/items/${id}/files/${filled.text('file')}` }),
  follow: ({ id }) => ({ method: 'PUT', path: `/items/${id}/follow` }),
  unfollow: ({ id }) => ({ method: 'DELETE', path: `/items/${id}/follow` }),
  react: ({ id }, filled) => ({
    method: filled.text('given') === '' ? 'DELETE' : 'PUT',
    path: `/items/${id}/notes/${filled.text('note')}/reactions/${filled.text('reaction')}`,
  }),
  label: ({ id }, filled) => {
    const name = filled.text('label');
    return {
      method: 'PATCH',
      path: `/items/${id}`,
      body: filled.text('given') === ''
        ? { remove_labels: [name], reason: `Took the label ${name} off` }
        : { add_labels: [name], reason: `Added the label ${name}` },
    };
  },
  'make-label': (_, filled) => ({ method: 'PUT', path: '/labels', body: { name: filled.text('name') } }),
  claim: (subject, filled) => {
    const who = filled.text('who');
    return who === 'agents' || who === 'me' ? CLAIMED_FOR[who](subject, filled) : null;
  },
  stop: ofRun('stop'),
  resume: ofRun('resume'),
  'bring-in-base': ofRun('bring_in_base'),
  publish: ofRun('publish'),
  retarget: retargeted,
  'go-on-from': goneOnFrom,
  withdraw: (_, filled) => ({ method: 'DELETE', path: `/run-orders/${filled.text('order')}` }),
  tell: (subject, filled) => {
    const { body, ...change } = saidToRun(subject, filled);
    return { makes: true, ...change, body: { ...body, pictures: filled.all('picture'), ...wishSent(filled) } };
  },
  // It names its key itself: a message without an answer goes again under the same one after a reload too.
  // It says nothing of pictures and of what is asked for, so those of the words it is added to stay with them.
  remark: (subject, filled) => {
    const { body, ...change } = saidToRun(subject, filled);
    return { ...change, body: { ...body, key: filled.text('key') } };
  },
  'ask-review': (_, filled) => (filled.text('run') === ''
    ? null
    : { makes: true, method: 'PUT', path: wordsPath(filled), body: reviewSent(filled) }),
  'go-back': (_, filled) => {
    const body = backSent(filled);
    return filled.text('run') === '' || body === null ? null : { makes: true, method: 'PUT', path: wordsPath(filled), body };
  },
  untell: (_, filled) => ({ method: 'DELETE', path: `${wordsPath(filled)}?${new URLSearchParams({ key: filled.text('key') })}` }),
  'name-run': keptOfRun('name', 'name'),
  'name-session': (_, filled) => (filled.text('run') === '' || filled.text('session') === ''
    ? null
    : { method: 'PATCH', path: marksPath(filled.text('run')), body: { session_names: { [filled.text('session')]: filled.text('name') } } }),
  'note-run': keptOfRun('note', 'text'),
  hold: ({ id }, filled) => (filled.text('until') === 'until_item' && filled.text('reaches') === 'done'
    ? { method: 'POST', path: `/items/${id}/dependencies`, body: { blocked_by: Number(filled.text('item')) } }
    : {
      makes: true,
      method: 'POST',
      path: `/items/${id}/holds`,
      body: { until: WAITS[filled.text('until')]?.(filled), text: filled.text('text') },
    }),
  lift: ({ id }, filled) => (filled.text('hold') === ''
    ? null
    : {
      method: 'DELETE',
      path: `/items/${id}/holds/${filled.text('hold')}?${new URLSearchParams({ reason: filled.text('reason') })}`,
    }),
  release: ({ id }) => ({ method: 'POST', path: `/items/${id}/release`, body: {} }),
  reorder: ({ id }, filled) => ({
    method: 'POST',
    path: `/items/${id}/move`,
    body: { ...placed(filled.text('place')), reason: filled.text('reason') },
  }),
  'to-qa': (subject, filled) => toStage(subject, 'ready_for_qa', ['claimed', 'in_review'], filled),
  'from-qa': (subject, filled) => toStage(subject, 'claimed', ['ready_for_qa'], filled),
  'to-work': (subject, filled) => toStage(subject, 'claimed', ['in_review'], filled),
  drop: ({ id }, filled) => ({ method: 'POST', path: `/items/${id}/drop`, body: { reason: filled.text('reason') } }),
  'part-of': ({ id }, filled) => ({
    method: 'PATCH',
    path: `/items/${id}`,
    body: { parent: Number(filled.text('item')), reason: filled.text('reason') },
  }),
  apart: ({ id }, filled) => (filled.text('parent') === ''
    ? null
    : {
      method: 'PATCH',
      path: `/items/${id}`,
      body: { parent: null, only_from_parent: Number(filled.text('parent')), reason: filled.text('reason') },
    }),
  wait: ({ id }, filled) => ({ method: 'POST', path: `/items/${id}/dependencies`, body: { blocked_by: Number(filled.text('item')) } }),
  'wait-no-more': ({ id }, filled) => (filled.text('item') === ''
    ? null
    : { method: 'DELETE', path: `/items/${id}/dependencies?${new URLSearchParams({ blocked_by: filled.text('item') })}` }),
  link: ({ id }, filled) => ({
    method: 'POST',
    path: `/items/${id}/links`,
    body: { to: Number(filled.text('item')), kind: filled.text('kind') },
  }),
  'record-pr': ({ id }, filled) => ({
    method: 'POST',
    path: `/items/${id}/review`,
    body: { pr: pullNamed(filled.text('pr')), ...(filled.text('more') === '' ? {} : { more: true }) },
  }),
  'drop-pr': ({ id }, filled) => ({ method: 'POST', path: `/items/${id}/review/drop`, body: { pr: filled.text('pr') } }),
  write: ({ id }, filled) => ({
    makes: true,
    method: 'POST',
    path: '/threads',
    body: { item: id, to: filled.text('to'), subject: filled.text('subject'), body: filled.text('body') },
  }),
  unlink: (_, filled) => (filled.text('from') === ''
    ? null
    : {
      method: 'DELETE',
      path: `/items/${filled.text('from')}/links?${new URLSearchParams({ to: filled.text('to'), kind: filled.text('kind'), reason: filled.text('reason') })}`,
    }),
});

/**
 * The change a filled form makes; `null` when it changes nothing.
 * @param {Ask} ask
 * @param {Subject} subject
 * @param {Filled} filled
 * @param {readonly Similar[]} similar the items the form was asked to answer about
 * @returns {Change | null}
 */
export const changeOf = (ask, subject, filled, similar) => CHANGES[ask](subject, filled, similar);
