// @ts-check
/**
 * What is beyond the bounds of the form of what agents are given, said before it is sent. The machine judges
 * every change again. Which names of variables are kept from agents, and what a program or an address has to
 * be, it alone tells. Pure.
 */

import { VARIABLE_NAME, bytesIn, faultOf, faultOfAny } from './machine-typed-text.js';

/** @typedef {import('./machine-tools.js').Fault} Fault */
/** @typedef {import('./machine-tools.js').Field} Field */
/** @typedef {import('./machine-tools.js').Place} Place */
/** @typedef {import('./machine-tools-form.js').WantedAgent} WantedAgent */
/** @typedef {import('./machine-tools-form.js').WantedServer} WantedServer */

/** What there can be the most of, in characters and bytes where that is said. */
export const MOST = Object.freeze({
  servers: 10, arguments: 20, headers: 10, variables: 30, nameChars: 40, textBytes: 1000, valueBytes: 4000, formBytes: 64 * 1024,
});

const UNFIT = Object.freeze({ name: /[^A-Za-z0-9_-]|_$/, line: /\p{Cc}/u, url: /[\p{Cc}\p{White_Space}\\]/u, header: /[^A-Za-z0-9!#$%&'*+.^_`|~-]/ });

/** Something of a request that cannot be so, by the place that the machine would name. @typedef {{ place: Place, why: Fault }} Stop */

/** The same inside a server or an agent. @typedef {{ field: Field, item: number | null, why: Fault | null }} Inside */

/** Whether a text is longer than one of a server can be. @param {string} text */
const isLong = (text) => bytesIn(text) > MOST.textBytes;

/** What the name of a variable breaks. @param {string} name */
const ofVariable = (name) => faultOf(name, bytesIn(name) > VARIABLE_NAME.bytes, VARIABLE_NAME.unfit);

/** The rule about two of the same, for one whose name is among those before it. @param {readonly string[]} names @param {number} at @returns {Fault | null} */
const ofSame = (names, at) => (names.indexOf(names[at] ?? '') < at ? 'twice' : null);

/** @param {{ command: string, arguments: readonly string[] }} program @returns {readonly Inside[]} */
const inProgram = ({ command, arguments: args }) => [
  { field: 'command', item: null, why: faultOf(command, isLong(command), UNFIT.line) },
  { field: 'argument', item: null, why: args.length > MOST.arguments ? 'many' : null },
  ...args.map((one, item) => /** @type {Inside} */ ({ field: 'argument', item, why: faultOfAny(one, isLong(one), UNFIT.line) })),
];

/** @param {{ url: string, headers: readonly import('./machine-tools.js').Header[] }} address @returns {readonly Inside[]} */
const inAddress = ({ url, headers }) => {
  const names = headers.map(({ name }) => name.toLowerCase());
  return [
    { field: 'url', item: null, why: faultOf(url, isLong(url), UNFIT.url) },
    { field: 'header', item: null, why: headers.length > MOST.headers ? 'many' : null },
    ...headers.flatMap(({ name, variable }, item) => /** @type {readonly Inside[]} */ ([
      { field: 'header', item, why: faultOf(name, isLong(name), UNFIT.header) ?? ofSame(names, item) },
      { field: 'header_variable', item, why: ofVariable(variable) },
    ])),
  ];
};

/** @param {readonly WantedServer[]} servers @returns {readonly { place: Place, why: Fault | null }[]} */
const inServers = (servers) => {
  const names = servers.map(({ name }) => name);
  return [
    { place: { part: 'servers', row: null, field: null, item: null }, why: servers.length > MOST.servers ? 'many' : null },
    ...servers.flatMap(({ name, is }, row) => [
      /** @type {Inside} */ ({ field: 'name', item: null, why: faultOf(name, [...name].length > MOST.nameChars, UNFIT.name) ?? ofSame(names, row) }),
      ...('program' in is ? inProgram(is.program) : inAddress(is.address)),
    ].map(({ field, item, why }) => ({ place: /** @type {Place} */ ({ part: 'servers', row, field, item }), why }))),
  ];
};

/** @param {WantedAgent} agent @param {number} row @returns {readonly { place: Place, why: Fault | null }[]} */
const inAgent = ({ environment }, row) => {
  const variables = environment ?? [];
  const names = variables.map(({ name }) => name);
  return /** @type {readonly Inside[]} */ ([
    { field: 'variable', item: null, why: variables.length > MOST.variables ? 'many' : null },
    ...variables.flatMap(({ name, value }, item) => [
      { field: 'variable', item, why: ofVariable(name) ?? ofSame(names, item) },
      { field: 'value', item, why: faultOfAny(value, bytesIn(value) > MOST.valueBytes, UNFIT.line) },
    ]),
  ]).map(({ field, item, why }) => ({ place: { part: 'agents', row, field, item }, why }));
};

/**
 * The first thing in a request that is beyond the bounds of the form; last, that all of it is too long.
 * @param {import('./machine-tools-form.js').WantedTools} wanted
 * @returns {Stop | null}
 */
export const stopOf = (wanted) => {
  /** @type {readonly { place: Place, why: Fault | null }[]} */
  const told = [
    ...inServers(wanted.servers ?? []),
    ...wanted.agents.flatMap(inAgent),
    { place: { part: 'form', row: null, field: null, item: null }, why: bytesIn(JSON.stringify(wanted)) > MOST.formBytes ? 'large' : null },
  ];
  return told.flatMap(({ place, why }) => (why === null ? [] : [{ place, why }]))[0] ?? null;
};
