// @ts-check
/**
 * Parsing what comes from outside a script — an event of the stream, an answer of the server, an
 * attribute of the page — into typed values. Each parser takes the value and the path it was found
 * at, and either answers it typed or throws a `ContractError` that names the path.
 */

/** A value that does not have the shape its source promises. */
export class ContractError extends Error {
  /**
   * @param {string} path where in the data the shape broke
   * @param {string} expected what was expected there
   */
  constructor(path, expected) {
    super(`${path}: expected ${expected}`);
    this.name = 'ContractError';
    /** @readonly */
    this.path = path;
  }
}

/**
 * Parses the value found at a path.
 * @template T
 * @typedef {(value: unknown, path: string) => T} Parse
 */

/**
 * @param {unknown} value
 * @returns {value is Record<string, unknown>}
 */
export const isRecord = (value) => typeof value === 'object' && value !== null && !Array.isArray(value);

/** @type {Parse<Record<string, unknown>>} */
export const record = (value, path) => {
  if (!isRecord(value)) {
    throw new ContractError(path, 'an object');
  }
  return value;
};

/** @type {Parse<number>} */
export const id = (value, path) => {
  if (typeof value !== 'number' || !Number.isSafeInteger(value) || value < 1) {
    throw new ContractError(path, 'a positive integer');
  }
  return value;
};

/** @type {Parse<number>} */
export const count = (value, path) => {
  if (typeof value !== 'number' || !Number.isSafeInteger(value) || value < 0) {
    throw new ContractError(path, 'a whole number from 0');
  }
  return value;
};

/** @type {Parse<string>} */
export const text = (value, path) => {
  if (typeof value !== 'string') {
    throw new ContractError(path, 'a string');
  }
  return value;
};

/** @type {Parse<Date>} */
export const instant = (value, path) => {
  const at = new Date(text(value, path));
  if (Number.isNaN(at.getTime())) {
    throw new ContractError(path, 'a time');
  }
  return at;
};

/** @type {Parse<boolean>} */
export const flag = (value, path) => {
  if (typeof value !== 'boolean') {
    throw new ContractError(path, 'true or false');
  }
  return value;
};

/**
 * A list whose every member `each` parses.
 * @template T
 * @param {Parse<T>} each
 * @returns {Parse<T[]>}
 */
export const list = (each) => (value, path) => {
  if (!Array.isArray(value)) {
    throw new ContractError(path, 'a list');
  }
  return value.map((member, index) => each(member, `${path}[${index}]`));
};

/**
 * What `parse` answers, or `null` where the value is `null` or absent.
 * @template T
 * @param {Parse<T>} parse
 * @returns {Parse<T | null>}
 */
export const nullable = (parse) => (value, path) => (value === null || value === undefined ? null : parse(value, path));

/**
 * One of the names given.
 * @template {string} T
 * @param {readonly T[]} names
 * @returns {Parse<T>}
 */
export const oneOf = (names) => (value, path) => {
  const known = names.find((name) => name === value);
  if (known === undefined) {
    throw new ContractError(path, names.join(' or '));
  }
  return known;
};
