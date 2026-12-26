// @ts-check
/**
 * The colours of the page's stylesheet as numbers, for what is painted by hand. A token there holds a
 * colour for the light and one for the dark, so its text is no colour to paint or to mix with: the
 * browser is asked what the token comes to where an element stands.
 */

/**
 * What the colours of the page are for an element, as `#rrggbb` by the names of their tokens. The
 * element has each for its own text colour while it is asked, so it is one that shows no text, as a
 * canvas is. Where the system forces the colours of texts, the element is let have its own.
 * @param {HTMLElement} element
 * @returns {(name: string) => string}
 */
export function pageColours(element) {
  const { style } = element;
  const shown = getComputedStyle(element);
  return (name) => {
    style.setProperty('forced-color-adjust', 'none');
    style.color = `var(${name})`;
    const parts = shown.color.match(/[\d.]+/g) ?? [];
    style.removeProperty('color');
    style.removeProperty('forced-color-adjust');
    return `#${parts.slice(0, 3).map((part) => Math.round(Number(part)).toString(16).padStart(2, '0')).join('')}`;
  };
}
