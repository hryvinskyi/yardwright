// @ts-check
/**
 * The script of the sign-in page: the server names in its address that a person was signed out, and only
 * then what the tab kept for them goes.
 */

import { forgetSignedOut } from './sign-out.js';

if (new URL(window.location.href).searchParams.has('signed_out')) {
  forgetSignedOut(() => window.sessionStorage);
}
