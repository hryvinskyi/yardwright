// @ts-check
/** What the form of what agents are given calls things, and how it says that something cannot be so. Pure. */

import { IN_FILE, ORIGIN_UNKNOWN } from './machine-form-words.js';
import { DOES } from './machine-roles.js';
import { MOST } from './machine-tools-bounds.js';
import { VARIABLE_NAME } from './machine-typed-text.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./machine-tools.js').Fault} Fault */
/** @typedef {import('./machine-tools.js').Field} Field */
/** @typedef {import('./machine-tools.js').Place} Place */
/** @typedef {import('./machine-tools.js').ServerIs} ServerIs */
/** @typedef {Readonly<Partial<Record<Fault, string>>>} Faults */

/** What a list says that takes no more. */
export const FULL = Object.freeze({
  servers: tr('There can be {most} tool servers at most.', { most: MOST.servers }),
  arguments: tr('A program is started with {most} arguments at most.', { most: MOST.arguments }),
  headers: tr('There can be {most} headers at most.', { most: MOST.headers }),
  variables: tr('An agent is given {most} variables at most.', { most: MOST.variables }),
});

const TEXT_LONG = tr('This is longer than {bytes} bytes.', { bytes: MOST.textBytes });
const EXPANDS = tr('This has ${ in it, but no variable is put in its place here.');
const VARIABLE_CHARACTER = tr('A name has only the letters A to Z, digits and _, and begins with no digit.');
const VARIABLE_LONG = tr('A name is not longer than {bytes} bytes.', { bytes: VARIABLE_NAME.bytes });
const NOT_TAKEN = tr('The program of this agent takes none of these. What it has can only be removed.');

/** What is said at each field. @type {Readonly<Record<Field, Faults>>} */
const OF_FIELD = Object.freeze({
  was: { was: ORIGIN_UNKNOWN },
  name: {
    empty: tr('Name the tool server, or remove it.'),
    long: tr('A name has at most {most} characters.', { most: MOST.nameChars }),
    character: tr('A name has only the letters A to Z, digits, - and _, and does not end with _.'),
    twice: tr('Another tool server has the same name.'),
    two_underscores: tr('A name has no two _ beside each other.'),
  },
  command: {
    empty: tr('Write the program, or remove the tool server.'),
    long: TEXT_LONG,
    character: tr('A program is one line, without control characters.'),
    expands: EXPANDS,
    home_directory: tr('Write the whole path. A ~ at the beginning is not replaced here.'),
  },
  argument: { many: FULL.arguments, long: TEXT_LONG, character: tr('An argument has no control characters, such as a tab.'), expands: EXPANDS },
  url: {
    empty: tr('Write the address, or remove the tool server.'),
    long: TEXT_LONG,
    character: tr('An address has no spaces, no \\ and no control characters.'),
    expands: EXPANDS,
    no_address: tr('Write an address that begins with http:// or https:// and names a host.'),
    sign_in: tr('Write no name and no password into an address. A header can take one from a variable.'),
  },
  header: {
    many: FULL.headers,
    empty: tr('Name the header, or remove the row.'),
    long: TEXT_LONG,
    character: tr('The name of a header has no spaces and no :.'),
    twice: tr('Another header of this address has the same name.'),
  },
  header_variable: { empty: tr('Name the variable that holds the value.'), long: VARIABLE_LONG, character: `${tr('Write the name of a variable here, not its value.')} ${VARIABLE_CHARACTER}` },
  variable: {
    many: FULL.variables,
    empty: tr('Name the variable, or remove the row.'),
    long: VARIABLE_LONG,
    character: VARIABLE_CHARACTER,
    twice: tr('This agent has another variable of this name.'),
    reserved: tr('yw, git or the system goes by this variable, so no agent is given it.'),
    not_taken: NOT_TAKEN,
    in_file: IN_FILE,
  },
  value: { long: tr('A value is not longer than {bytes} bytes.', { bytes: MOST.valueBytes }), character: tr('A value is one line, without control characters.'), not_taken: NOT_TAKEN },
  server: {
    no_server: tr('There is no tool server of this name.'),
    not_for_reviewer: tr('An agent that reviews is given no tool servers.'),
    not_taken: NOT_TAKEN,
    twice: tr('This agent has this tool server already.'),
    in_file: IN_FILE,
  },
});

/** What is said of a server, an agent or a list as a whole. @type {Readonly<Record<import('./machine-tools.js').Part, Faults>>} */
const OF_WHOLE = Object.freeze({
  form: { large: tr('All that agents are given is longer than {size} KiB. Make it shorter.', { size: MOST.formBytes / 1024 }) },
  servers: { many: FULL.servers, no_server: tr('An agent is given a tool server that is not there.'), in_file: IN_FILE },
  agents: { no_agent: tr('The file has no such agent any more.'), twice: tr('This agent is there twice.'), in_file: IN_FILE },
});

/**
 * Why something cannot be so.
 * @param {Place} place
 * @param {Fault} fault
 */
export const faultSaid = ({ part, field, item }, fault) => {
  const words = (field === null ? OF_WHOLE[part] : OF_FIELD[field])[fault] ?? tr('The machine does not take this.');
  return field === 'argument' && item !== null ? tr('Line {line}: {words}', { line: item + 1, words }) : words;
};

/** What is said of variables or of servers that are more than the form holds. */
export const LONGER_THAN_FORM = Object.freeze({
  variables: tr('The variables here are more than this form holds. Change them in .git/yw/run.toml of that checkout.'),
  servers: tr('The tool servers here are more than this form holds. Change them in .git/yw/run.toml of that checkout.'),
});

/** An argument as it is told in one line with others. @param {string} text */
const argumentSaid = (text) => (text === '' || /\s/.test(text) ? `“${text}”` : text);

/** @param {ServerIs} is */
const isSaid = (is) => (is.kind === 'program'
  ? [is.command, ...is.arguments.map(argumentSaid)].join(' ')
  : [is.url, ...is.headers.map(({ name, variable }) => tr('{name} from {variable}', { name, variable }))].join(', '));

/** A server of the file in one line. @param {import('./machine-tools.js').Server} server */
export const serverSaid = ({ name, is }) => `${name}: ${isSaid(is)}`;

/**
 * An agent that the file has no more.
 * @param {Pick<import('./machine-tools.js').Agent, 'profile' | 'role'>} agent
 * @param {Pick<import('./machine-tools.js').Standing, 'agents'>} standing what the file says now
 */
export const goneSaid = ({ profile, role }, { agents }) => (agents.some((agent) => agent.profile === profile)
  ? tr('no agent for “{does}” in the profile {profile}. What you typed for it is gone.', { does: DOES[role], profile: String(profile) })
  : tr('no profile {profile}. What you typed for it is gone.', { profile: String(profile) }));

/**
 * What an agent gets, in a few words.
 * @param {number | null} variables how many it has, `null` where only the file shows them
 * @param {readonly string[]} servers the names of those it is given
 */
export const lineSaid = (variables, servers) => {
  const ofVariables = variables === null ? tr('variables in the file') : variables === 0 ? null : trCount('1 variable', '{count} variables', variables);
  return [ofVariables, ...servers].filter((one) => one !== null).join(', ') || tr('nothing more');
};
