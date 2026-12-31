// @ts-check
/** That a machine said it listens no more, as somebody asked it to. */

import { nullable, oneOf, record } from './shape.js';

/**
 * What the machine answered; `null` while it did not.
 * @param {unknown} body the parsed JSON
 * @returns {'ends' | null}
 * @throws {import('./shape.js').ContractError} when the answer is not of that shape
 */
export const parseEndAnswer = (body) => nullable(oneOf(/** @type {const} */ (['ends'])))(record(body, '$').answer, '$.answer');
