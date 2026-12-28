// @ts-check

/** Whether nothing of the page has the focus, as when what had it is gone or locked. */
export const isFocusLost = () => (document.activeElement ?? document.body) === document.body;
