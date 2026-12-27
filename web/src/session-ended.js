// @ts-check
/**
 * The script of the page that answers when the session ended: signing in from it also leads back to the
 * part of the address after `#`, which a browser keeps to itself.
 */

import { mountSignInLinks } from './sign-in-link.js';

mountSignInLinks(document, { login: '/ui/login', address: { readable: () => window.location.href } });
