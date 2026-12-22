// @ts-check

const preference = 'yw.question-notifications';
const control = '[data-question-notifications]';

/**
 * Track only unanswered turns. A refreshed page establishes a baseline.
 * @returns {(keys: readonly string[]) => boolean}
 */
export function newQuestions() {
  /** @type {Set<string> | undefined} */
  let previous;
  return keys => {
    const known = previous;
    previous = new Set(keys);
    return known !== undefined && keys.some(key => !known.has(key));
  };
}

/**
 * The opt-in lasts for this tab. The system notification carries no task data.
 * @param {Document} doc
 * @param {Window & typeof globalThis} win
 */
export function questionNotifications(doc, win) {
  const Notice = win.Notification;
  const arrived = newQuestions();
  let enabled = false;
  let pending = false;
  let message = '';
  /** @type {Notification | undefined} */
  let current;
  try {
    enabled = Notice?.permission === 'granted' && win.sessionStorage.getItem(preference) === 'on';
  } catch {
    // When storage is unavailable, the page starts with alerts off.
    enabled = false;
  }

  function render() {
    const button = doc.querySelector(control);
    const status = doc.querySelector('[data-question-notification-status]');
    if (!button || !status) return;
    const denied = Notice?.permission === 'denied';
    button.toggleAttribute('hidden', !Notice || denied);
    button.toggleAttribute('disabled', pending);
    button.textContent = enabled ? 'Turn off browser alerts' : 'Enable browser alerts';
    status.textContent = !Notice ? 'Browser alerts are unavailable here.'
      : denied ? 'Allow notifications in your browser settings to receive alerts.'
      : message || (enabled ? 'Alerts are on while this tab is open.' : '');
  }

  /** @param {boolean} value */
  function remember(value) {
    enabled = value;
    try {
      if (enabled) win.sessionStorage.setItem(preference, 'on');
      else win.sessionStorage.removeItem(preference);
    } catch {
      message = enabled ? 'Alerts are on until you leave this page.' : 'Alerts are off on this page.';
    }
  }

  doc.addEventListener('click', async (event) => {
    if (!Notice || pending || !(event.target instanceof win.Element) || !event.target.closest(control)) return;
    message = '';
    if (enabled) {
      remember(false);
      current?.close();
    } else {
      pending = true;
      render();
      try {
        const permission = Notice.permission === 'default'
          ? await Notice.requestPermission() : Notice.permission;
        remember(permission === 'granted');
        if (permission === 'default') message = 'Browser alerts are still off.';
      } catch {
        message = 'This browser could not enable alerts.';
      } finally {
        pending = false;
      }
    }
    render();
  });

  function show() {
    try {
      const alert = new Notice('An agent needs your answer', {
        body: 'Open your questions in yw.', tag: 'yw-questions',
      });
      current = alert;
      alert.onclick = () => {
        alert.close();
        win.focus();
        const link = doc.querySelector('[data-questions-link]');
        if (link instanceof win.HTMLAnchorElement && link.origin === win.location.origin
          && win.location.pathname !== link.pathname) win.location.assign(link.href);
      };
    } catch {
      remember(false);
      message = 'This browser could not show an alert. Check your questions here.';
    }
  }

  render();
  return {
    active: () => enabled && Notice.permission === 'granted',
    /** @param {readonly string[]} keys */
    update(keys) {
      const fresh = arrived(keys);
      if (enabled && Notice.permission !== 'granted') remember(false);
      if (keys.length === 0 || !enabled) current?.close();
      if (enabled && fresh) show();
      render();
    },
  };
}
