// @ts-check
/**
 * What a member's machine sends to the server: that it listens for what the board asks of it, how it takes
 * that and answers it, where a run stands, what its agents did and changed, the pictures its story names, a
 * question to the member, and how the run is given what somebody said to it.
 */

import { REQUEST_TIMEOUT_MS, isRecord, post, send, textUnder } from './api-request.js';
import { claimItem, openSession } from './yw-api.js';

/** How many steps of a run the server takes at once. */
const STEPS_AT_ONCE = 100;

/** A machine as it names itself: 32 lowercase hexadecimal characters, and its host name. @typedef {{ id: string, host: string }} Machine */

/** What the board asked of a machine, as the machine is told it. @typedef {{ id: number, kind: string, item?: number, areas?: string[], base?: string, profile?: string, pipeline?: string, run?: string, from?: Record<string, unknown>, branch?: string, opens?: string, moved?: boolean, head?: string }} Order */

/** What a member asks of a run's machine while they look at the run. @typedef {{ id: number, run: string, want: string, sought?: string, loses?: string, part?: { number: number, place: 'end' | { before: number } | { after: number } } }} RunAsk */

/**
 * What a member asks of a checkout: how its runs work, to have that changed, something only the machine can open,
 * the names of its files, what a run can begin from there, something about its candidates, or to listen no more.
 * @typedef {{ id: number, want: 'read' } | { id: number, want: 'change', key: string, seen: string, wanted: Record<string, any> } | { id: number, want: 'sealed', sealed: string } | { id: number, want: 'files', sought?: string } | { id: number, want: 'starts', search?: string } | { id: number, want: 'candidates', candidates: Record<string, unknown> & { do: string, key?: string, candidate?: string } } | { id: number, want: 'end' }} SetupAsk
 */

/**
 * Says that a checkout of `api` on a machine listens for what its member asks on the board, as the
 * machine does every other second.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {string} checkout
 * @param {Machine} machine
 * @param {{ room?: number, resting?: string[], repository?: string, lacks?: string[], agents?: Record<string, unknown>, pipelines?: Record<string, unknown>, answer_only?: string[], shows_setup?: boolean, takes_commands?: boolean, names_files?: boolean, begins_from?: boolean, ends_and_checks?: boolean, keeps_candidates?: boolean }} [over]
 * @param {string | null} [program] the yw that listens, as it names itself
 * @returns {Promise<{ waiting: Order[], asks: RunAsk[], setupAsks: SetupAsk[] }>} what waits for that checkout, what
 *   is asked of the runs of that machine, and what of how its runs work
 */
export async function hearAll(baseUrl, token, checkout, machine, over = {}, program = null) {
  const says = { machine, repository: 'api', room: 2, resting: [], ...over };
  const body = await send(baseUrl, token, 'PUT', `/v1/run-listeners/${checkout}`, says, 200, program, true);
  if (!isRecord(body) || !Array.isArray(body.waiting) || !Array.isArray(body.asks) || !Array.isArray(body.setup_asks)) {
    throw new Error('the answer says nothing of what waits');
  }
  return { waiting: body.waiting, asks: body.asks, setupAsks: body.setup_asks };
}

/**
 * Listens as {@link hearAll} does, for what waits for the checkout alone.
 * @param {Parameters<typeof hearAll>} says
 * @returns {Promise<Order[]>}
 */
export const listenForRuns = async (...says) => (await hearAll(...says)).waiting;

/**
 * Says that a checkout listens no more, as it does when it ends.
 * @param {string} baseUrl
 * @param {string} token
 * @param {string} checkout
 * @returns {Promise<void>}
 */
export async function leaves(baseUrl, token, checkout) {
  await send(baseUrl, token, 'DELETE', `/v1/run-listeners/${checkout}`, undefined, 200);
}

/**
 * Answers what a member asked of a run, as its machine does.
 * @param {string} baseUrl
 * @param {string} token
 * @param {string} run
 * @param {number} ask
 * @param {Record<string, unknown>} answer
 * @returns {Promise<void>}
 */
export async function answerAsk(baseUrl, token, run, ask, answer) {
  await send(baseUrl, token, 'PUT', `/v1/runs/${run}/asks/${ask}`, answer, 200);
}

/**
 * Answers what a member asked of how the runs of a checkout work, as its machine does.
 * @param {string} baseUrl
 * @param {string} token
 * @param {string} checkout
 * @param {number} ask
 * @param {unknown} answer
 * @returns {Promise<void>}
 */
export async function answerSetupAsk(baseUrl, token, checkout, ask, answer) {
  await send(baseUrl, token, 'PUT', `/v1/run-listeners/${checkout}/asks/${ask}`, { answer }, 200);
}

/**
 * Takes what the board asked, as the machine does before it begins; `run` is the key it made for a
 * start, and none for anything else.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} order
 * @param {string} checkout
 * @param {string | null} [run]
 * @returns {Promise<void>}
 */
export async function takeOrder(baseUrl, token, order, checkout, run = null) {
  await send(baseUrl, token, 'POST', `/v1/run-orders/${order}/take`, { listener: checkout, run }, 200);
}

/**
 * Answers what the board asked: done, or refused in the machine's own words.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} order
 * @param {string} checkout
 * @param {string | null} [refused]
 * @returns {Promise<void>}
 */
export async function endOrder(baseUrl, token, order, checkout, refused = null) {
  await send(baseUrl, token, 'POST', `/v1/run-orders/${order}/end`, { listener: checkout, refused }, 200);
}

/**
 * A picture as the story of a run names it.
 * @typedef {{ sha256: string, width: number, height: number, size: number, commit: string }} NamedPicture
 */

/**
 * What the change a run published is about, as its machine tells it.
 * @typedef {object} RunStory
 * @property {string} title
 * @property {string} [why]
 * @property {string[]} changes
 * @property {string[]} checks
 * @property {number} [more_checks]
 * @property {string} pull
 * @property {boolean} shared
 * @property {{ name: string, caption: string, before?: NamedPicture, after?: NamedPicture, missing?: string }[]} [views]
 *   each with how it looks after the change, or with why nobody has a picture of that
 * @property {string} [no_views]
 */

/**
 * Where a run stands, as its machine reports it; what is left out reads as a first round at work.
 * @typedef {{ state: string, held_up?: boolean, round?: number, checks?: { passed: number, total: number }, pipeline?: { name: string, step: string, number: number, of: number }, reason?: string, machine?: Machine, spending?: Record<string, { taken: number, partial?: boolean, limit?: number }>, sessions?: { current: number, list: readonly Record<string, unknown>[], takes?: readonly string[], put_off?: { key: string, why: string }, turns?: readonly object[], returns?: readonly object[] }, story?: RunStory, began?: Record<string, unknown>, drift?: { target?: string, head?: string, unpublished?: true, goes_back?: true, without_files?: true } }} RunStanding
 */

/**
 * How a machine reports a run on an item, each report later than the one before.
 * @param {string} baseUrl
 * @param {string} token the token of the member who runs it
 * @param {number} itemId
 * @param {string} run
 * @param {string | null} [claimedAt] when the claim was made that it works under
 * @returns {(standing: RunStanding) => Promise<void>}
 */
export function runOn(baseUrl, token, itemId, run, claimedAt = null) {
  let seq = 0;
  return async (standing) => {
    seq += 1;
    await send(
      baseUrl,
      token,
      'PUT',
      `/v1/runs/${run}`,
      { seq, items: [{ item: itemId, claimed_at: claimedAt }], round: 1, ...standing },
      200,
    );
  };
}

/**
 * A managed run of a member: claims an item from a session of its own on a machine, and answers how
 * that machine then reports the run.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {number} itemId
 * @param {string} host
 * @param {string} run the run's key
 * @returns {Promise<(standing: RunStanding) => Promise<void>>}
 */
export async function startRun(baseUrl, token, itemId, host, run) {
  const session = await openSession(baseUrl, token, host);
  return runOn(baseUrl, token, itemId, run, await claimItem(baseUrl, token, itemId, session));
}

/**
 * Asks the member of `token` something as a run of theirs does: its question as a note, and the hold
 * under which the run waits for the answer.
 * @param {string} baseUrl
 * @param {string} token
 * @param {number} item
 * @param {string} run
 * @param {string} text
 * @returns {Promise<void>}
 */
export async function askFromRun(baseUrl, token, item, run, text) {
  const turn = 1;
  await post(baseUrl, token, `/v1/items/${item}/notes`, { text, run_note: { run, turn, kind: 'question' } });
  await post(baseUrl, token, `/v1/items/${item}/run-question-hold`, { run, turn });
}

/**
 * Sends a picture that the story of a run names, as its machine does once the report was taken.
 * @param {string} baseUrl
 * @param {string} token the token of the member who runs it
 * @param {string} run
 * @param {{ named: NamedPicture, content: Buffer }} picture
 * @returns {Promise<void>}
 */
export async function sendPicture(baseUrl, token, run, { named, content }) {
  const response = await fetch(`${baseUrl}/v1/runs/${run}/pictures/${named.sha256}`, {
    method: 'PUT',
    headers: { authorization: `Bearer ${token}`, 'content-type': 'image/png' },
    body: new Uint8Array(content),
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
  });
  if (response.status !== 204) {
    throw new Error(`the server did not take the picture: ${response.status} ${await response.text()}`);
  }
}

/**
 * Sends steps of a run as its machine does, each written down a second after the one before.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 * @param {number} from the number of the first of them
 * @param {readonly Record<string, unknown>[]} steps the kind of each and what it holds, and the helper
 *   whose step it is under `agent`
 */
export async function sendSteps(baseUrl, token, run, from, steps) {
  const began = Date.now() - steps.length * 1000;
  for (let sent = 0; sent < steps.length; sent += STEPS_AT_ONCE) {
    const part = steps.slice(sent, sent + STEPS_AT_ONCE).map((step, at) => ({
      seq: from + sent + at,
      at: new Date(began + (sent + at) * 1000).toISOString(),
      agent: null,
      ...step,
    }));
    await send(baseUrl, token, 'POST', `/v1/runs/${run}/steps`, { steps: part }, 200);
  }
}

/**
 * Tells what a run changed, as its machine does after a commit.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 * @param {string} head the last commit of the work
 * @param {readonly { path: string, from?: string, kind: string, added: number, removed: number, patch: unknown }[]} files
 * @param {number} [unnamed] how many more files it changed than it names
 */
export async function tellChanges(baseUrl, token, run, head, files, unnamed = 0) {
  /** @param {'added' | 'removed'} which */
  const all = (which) => files.reduce((sum, file) => sum + file[which], 0);
  const tally = { files: files.length + unnamed, added: all('added'), removed: all('removed') };
  await send(baseUrl, token, 'PUT', `/v1/runs/${run}/changes`, { changes: { base: 'b'.repeat(40), head, files, tally } }, 200);
}

/**
 * Says something to a run, as its member does from another place than the page.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 * @param {string} key the name of this sending
 * @param {string} text
 * @param {string} [insteadOf] the name under which what waits was sent, when this replaces it
 * @param {readonly string[]} [pictures] the names of the pictures sent for it; left out, those of what it replaces go on
 */
export async function sayToRun(baseUrl, token, run, key, text, insteadOf, pictures) {
  await send(baseUrl, token, 'PUT', `/v1/runs/${run}/words`, { key, text, instead_of: insteadOf, pictures }, 200);
}

/**
 * Sends a picture for what is going to be said to a run.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 * @param {string} key the name of this sending
 * @param {string} name
 * @param {Buffer} content
 */
export async function sendWordPicture(baseUrl, token, run, key, name, content) {
  const response = await fetch(`${baseUrl}/v1/runs/${run}/words/pictures/${key}?${new URLSearchParams({ name })}`, {
    method: 'PUT',
    headers: { authorization: `Bearer ${token}`, 'content-type': 'application/octet-stream' },
    body: new Uint8Array(content),
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
  });
  if (response.status !== 201) {
    throw new Error(`the picture ${name} was answered ${response.status}`);
  }
}

/** What a yw says that takes all that can go with words. */
const TAKES_ALL = 'pictures=true&wishes=new_session,agents,review,back';

/** What a run is given of words: what they ask for beside is `undefined` when that is nothing. @param {unknown} body */
const givenWords = (body) => ({
  key: textUnder(body, 'words', 'key'),
  text: textUnder(body, 'words', 'text'),
  wish: isRecord(body) && isRecord(body.words) ? body.words.wish : undefined,
});

/**
 * Asks what a member said to their run, as the process at its work does between two pieces of it.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 */
export async function takeWords(baseUrl, token, run) {
  return givenWords(await send(baseUrl, token, 'POST', `/v1/runs/${run}/words/take?${TAKES_ALL}`, {}, 200));
}

/**
 * Looks at what a member said to their run and does not take it, as the process at its work does first.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 */
export async function seeWords(baseUrl, token, run) {
  return givenWords(await send(baseUrl, token, 'GET', `/v1/runs/${run}/words?${TAKES_ALL}`, undefined, 200));
}

/**
 * Asks for what a member said to their run as a yw does that takes no pictures.
 * @param {string} baseUrl
 * @param {string} token the bearer token of the member who runs it
 * @param {string} run
 * @returns {Promise<boolean>} whether it was given anything
 */
export async function oldYwComes(baseUrl, token, run) {
  const body = await send(baseUrl, token, 'POST', `/v1/runs/${run}/words/take`, {}, 200);
  return isRecord(body) && body.words !== null;
}

/**
 * Says that the run has written down the words sent under `key`.
 * @param {string} baseUrl
 * @param {string} token
 * @param {string} run
 * @param {string} key
 */
export async function heardWords(baseUrl, token, run, key) {
  await send(baseUrl, token, 'POST', `/v1/runs/${run}/words/heard`, { key }, 200);
}
