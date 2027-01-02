// @ts-check
/**
 * An approved candidate beside its proposal: from which of the person's machines it can be published, what stops the
 * others, and what came of the last press. Pure: nothing here asks or draws.
 */

import { tellsNoMore } from './candidate-asked.js';
import { listed } from './candidate-facts.js';
import { lastOf } from './candidate-rows.js';
import { refusedWords } from './candidate-words.js';
import { id, list, oneOf, record, text } from './shape.js';
import { tr } from './translate.js';

/** @typedef {import('./candidate-answers.js').Here} Here */
/** @typedef {import('./candidate-answers.js').Kept} Kept */
/** @typedef {import('./candidate-desk.js').DeskState} DeskState */
/** @typedef {DeskState['places'][number]} PlaceState */
/** @typedef {DeskState['asks'][number]} Ask */
/** @typedef {import('./candidate-scenarios.js').Scenario} Scenario */

/**
 * The proposal that the page lets this person publish.
 * @typedef {object} Publishable
 * @property {string} candidate
 * @property {number} proposal
 * @property {boolean} goesOn whether something was begun outside before, or may have been
 * @property {string} name what the candidate is called
 * @property {string} recipient
 * @property {readonly string[]} changes what they are called
 * @property {string} commit the one that holds all changes
 */

/** What is said at the button: the page's words, and behind them those of the machine, line by line. @typedef {{ place: string, tone: 'plain' | 'busy' | 'warn' | 'bad', lead: string, words: string | null }} Said */

/**
 * @typedef {object} Publishing
 * @property {readonly Said[]} says
 * @property {readonly { id: string, label: string }[]} offers the places from which it can be published now
 * @property {boolean} goesOn whether an attempt before may have begun something
 */

/** What the last press came to at a place. `unheard`: nobody knows whether the machine heard of it; `unknown`: what it began may have been done or not. @typedef {Omit<Said, 'place'> & { is: 'going' | 'refused' | 'unheard' | 'unknown' }} Came */

/**
 * The proposal as the server writes it on the page.
 * @param {Readonly<Record<string, string | undefined>>} data the `data-*` attributes of its element
 * @returns {Publishable}
 * @throws {import('./shape.js').ContractError} when they are not of that shape
 */
export function publishableOf({ candidate, proposal, goesOn, publishes }) {
  const at = 'dataset.publishes';
  const raw = record(JSON.parse(text(publishes, at)), at);
  return {
    candidate: text(candidate, 'dataset.candidate'),
    proposal: id(Number(proposal), 'dataset.proposal'),
    goesOn: oneOf(['true', 'false'])(goesOn, 'dataset.goesOn') === 'true',
    name: text(raw.name, `${at}.name`),
    recipient: text(raw.recipient, `${at}.recipient`),
    changes: list(text)(raw.changes, `${at}.changes`),
    commit: text(raw.commit, `${at}.commit`),
  };
}

/** @param {string} host @returns {Came} */
const going = (host) => ({ is: 'going', tone: 'busy', lead: tr('Beginning on {host}…', { host }), words: null });

/** @param {string} host @param {string | null} words @returns {Came} */
const unknown = (host, words) => ({ is: 'unknown', tone: 'warn', lead: tr('It is not known what came of it on {host}.', { host }), words });

/**
 * What the last press came to at a place, whether it was made here or on another page. What is at work on a machine
 * that answers no more may have ended.
 * @param {PlaceState} place
 * @param {Ask | undefined} ask the last press on this page, when it was for this place
 * @param {number} proposal
 * @returns {Came | null}
 */
function cameTo({ host, here, standing }, ask, proposal) {
  const begun = (here?.processes ?? []).filter((process) => process.kind === 'publish' && process.proposal === proposal);
  const open = ask === undefined || ask.isSettled ? null : ask.standing;
  if (open === 'sending') {
    return going(host);
  }
  if (open === 'began' || begun.some(({ state }) => state.kind === 'runs')) {
    return tellsNoMore(standing) ? unknown(host, null) : going(host);
  }
  if (open === 'silent') {
    return { is: 'unheard', tone: 'warn', lead: tr('It is not known whether {host} began it.', { host }), words: null };
  }
  if (open === 'refused') {
    return { is: 'refused', tone: 'bad', lead: ask?.why ?? '', words: null };
  }
  const state = lastOf(begun)?.state;
  if (state?.kind === 'refused') {
    return { is: 'refused', tone: 'bad', lead: tr('{host} did not publish it:', { host }), words: state.said.words };
  }
  return state?.kind === 'unsure' ? unknown(host, state.said?.words ?? null) : null;
}

/** @typedef {Omit<Said, 'place'>} Stop */

/** @param {string} lead @returns {Stop} */
const plain = (lead) => ({ tone: 'plain', lead, words: null });

/** What keeps a scenario from being published on a machine. @param {Scenario} scenario @param {string} host @returns {Stop | null} */
function stopOf({ publication, lacks }, host) {
  if (publication === 'terminal') {
    return plain(tr('The file on {host} lets it be published from a terminal only.', { host }));
  }
  if (publication === 'none') {
    return plain(tr('The file on {host} names no way to publish it.', { host }));
  }
  const { first, more } = lacks.publication;
  if (first.length === 0) {
    return null;
  }
  const variables = listed(lacks.publication);
  const lack = first.length + more === 1
    ? tr('The publication takes {variables}, and yw on {host} does not have it.', { variables, host })
    : tr('The publication takes {variables}, and yw on {host} does not have them.', { variables, host });
  return { tone: 'warn', lead: `${lack} ${tr('To change that, end the listening there and start it again in a terminal where this is set.')}`, words: null };
}

/** What keeps a candidate from being published at a place that keeps it. @param {Kept} kept @param {Here} here @param {string} host @returns {Stop | null} */
function stopAt(kept, { scenarios }, host) {
  if (kept.kind === 'unreadable') {
    return { tone: 'warn', lead: refusedWords({ is: 'unreadable', words: kept.why }, host), words: null };
  }
  if (scenarios.is === 'no_file') {
    return plain(tr('The checkout on {host} has no file any more that says how to publish it.', { host }));
  }
  if (scenarios.is === 'unusable') {
    return { tone: 'warn', lead: tr('The file of candidates on {host} cannot be used:', { host }), words: scenarios.why };
  }
  const scenario = scenarios.first.find(({ name }) => name === kept.name);
  if (scenario !== undefined) {
    return stopOf(scenario, host);
  }
  // The machine itself refuses one that is not among those it did not tell of either.
  return scenarios.more > 0 ? null : plain(tr('The file on {host} does not name the scenario {name} any more.', { host, name: kept.name }));
}

/**
 * What stands at the button of a proposal, and where a press on it can lead.
 * @param {Pick<DeskState, 'places' | 'asks'>} state
 * @param {Pick<Publishable, 'candidate' | 'proposal' | 'goesOn'>} publishable
 * @returns {Publishing}
 */
export function publishingOf({ places, asks }, { candidate, proposal, goesOn }) {
  const last = asks.filter(({ want }) => want.do === 'publish' && want.proposal === proposal).at(-1);
  const stands = places.flatMap((place) => {
    const { id: at, host, label, here, listens } = place;
    const ask = last?.place === at ? last : undefined;
    const kept = here?.kept.find((one) => one.candidate === candidate);
    if (here === null || kept === undefined || (!listens && (ask === undefined || ask.isSettled))) {
      return [];
    }
    const came = cameTo(place, ask, proposal);
    // What another machine refused before the last press is over with it.
    const isOver = came?.is === 'refused' && last !== undefined && ask === undefined;
    return [{ at, label, came: isOver ? null : came, stop: stopAt(kept, here, host) }];
  });
  const under = stands.filter(({ came }) => came?.is === 'going');
  const shown = under.length > 0 ? under : stands;
  return {
    says: shown.flatMap(({ at, came, stop }) => [came, came?.is === 'going' ? null : stop].flatMap((one) => (one === null ? [] : [{ place: at, tone: one.tone, lead: one.lead, words: one.words }]))),
    offers: under.length > 0 ? [] : stands.filter(({ stop }) => stop === null).map(({ at, label }) => ({ id: at, label })),
    goesOn: goesOn || stands.some(({ came }) => came?.is === 'unknown'),
  };
}
