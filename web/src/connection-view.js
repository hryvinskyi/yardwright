// @ts-check
/**
 * How the page stands with its server, for what is drawn on it. The page says it once, at the root of what
 * it draws; the buttons that send something ask for it where they are drawn.
 */

import { CONNECTION_ID } from './connection-words.js';
import { createContext, h, useContext } from './preact.js';

/** @typedef {import('./connection.js').Standing} Standing */

/** What nobody said anything else of follows the work. @type {Standing & Pick<import('./page-connection.js').PageConnection, 'again'>} */
const FOLLOWING = Object.freeze({ link: 'live', asOf: new Date(0), again: () => {} });

const Connection = createContext(FOLLOWING);

/**
 * `view`, drawn as the page stands with its server now.
 * @param {Pick<import('./page-connection.js').PageConnection, 'standing' | 'again'>} connection
 * @param {import('preact').ComponentChild} view
 */
export const connected = (connection, view) => h(Connection.Provider, { value: { ...connection.standing(), again: connection.again }, children: view });

/** How the page stands with its server, and the way to read all of it again. */
export const useConnection = () => useContext(Connection);

/**
 * What a button that sends something is told while nothing would arrive: it stays where it is and can be
 * reached, and says why it does nothing.
 */
const HELD = Object.freeze({ 'aria-disabled': /** @type {const} */ ('true'), 'aria-describedby': CONNECTION_ID });

/**
 * A button that sends something to the server. Where it is stopped for a reason of its own, it goes on
 * saying that one.
 * @param {import('preact').ButtonHTMLAttributes<HTMLButtonElement> & import('preact').ClassAttributes<HTMLButtonElement>
 *   & { [name: `data-${string}`]: string | undefined }} props
 */
export function SendButton(props) {
  const isHeld = useConnection().link === 'lost' && props['aria-disabled'] !== 'true';
  return h('button', isHeld ? { ...props, ...HELD } : props);
}
