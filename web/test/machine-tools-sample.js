// @ts-check
/** What the agents of a machine are given, as the machine writes it, for the tests of what the page makes of it. */

import { parseToolsAnswer } from '../src/machine-tools.js';

/** A server that is a program, as the machine writes it. @param {string} name @param {string} command @param {readonly string[]} [args] */
export const program = (name, command, args = []) => ({ name, is: { program: { command, arguments: args } } });

/** One that is an address. @param {string} name @param {string} url @param {Readonly<Record<string, string>>} [headers] the variable of each */
export const address = (name, url, headers = {}) => ({
  name,
  is: { address: { url, headers: Object.entries(headers).map(([header, variable]) => ({ name: header, variable })) } },
});

/** @param {string} name @param {string} value */
export const variable = (name, value) => ({ name, value });

/** An agent that does the work. @param {string | null} profile @param {readonly object[]} variables @param {readonly string[]} servers @param {object} [over] */
export const works = (profile, variables, servers, over = {}) => ({
  agent: { ...(profile === null ? {} : { profile }), role: 'implementer' }, environment: { rows: variables }, servers, ...over,
});

/** An agent that reviews. @param {string | null} profile @param {readonly object[]} variables @param {object} [over] */
export const reviews = (profile, variables, over = {}) => ({
  agent: { ...(profile === null ? {} : { profile }), role: 'reviewer' }, environment: { rows: variables }, servers: null, ...over,
});

export const TRACKER = program('tracker', './bin/tracker-tools', ['--quiet']);
export const DOCS = address('docs', 'https://docs.example.com/mcp', { Authorization: 'DOCS_KEY' });

/** What the agents are given as it stands: the usual two, and one of the profile quick. @param {object} [over] */
export const stands = (over = {}) => ({
  servers: { rows: [TRACKER, DOCS] },
  agents: [works(null, [variable('LOG_LEVEL', 'debug')], ['tracker']), reviews(null, []), works('quick', [], [])],
  digest: 'a'.repeat(64),
  made: [],
  ...over,
});

/** The same, read. @param {object} [over] */
export const standing = (over) => {
  const read = parseToolsAnswer({ tools: { stands: stands(over) } });
  if (read.kind !== 'stands') {
    throw new Error('the sample is not what agents are given');
  }
  return read.standing;
};
