// The program behind the page. Every command answers with a promise; an error is a sentence to show.
const { core, event } = window.__TAURI__;

export const ask = (command, details) => core.invoke(command, details);
export const listen = (name, handle) => event.listen(name, ({ payload }) => handle(payload));

export const find = id => document.getElementById(id);

/** An element with attributes and children. Text is never read as HTML. */
export function make(tag, attributes = {}, ...children) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) {
    if (name.startsWith('on')) element.addEventListener(name.slice(2), value);
    else if (value === true) element.setAttribute(name, '');
    else if (value !== false && value != null) element.setAttribute(name, value);
  }
  element.append(...children);
  return element;
}

/**
 * The letter of a key, as the keyboard types it: Ctrl+Z of a French keyboard is where others have W. A keyboard for another
 * script gives the letter that an English one has in that place. Dvorak has its comma where others have W.
 */
export const letterOf = ({ key, code }) => (/^[a-z,]$/i.test(key) ? key : code.replace('Key', '')).toLowerCase();

/** Shows a text in its element, or hides the element when there is none. */
export function show(id, text) {
  const element = find(id);
  element.textContent = text || '';
  element.hidden = !text;
}

/** Errors are written for a list, so they begin with a small letter and have no full stop. */
export function sentence(error) {
  const text = String(error?.message || error);
  return text.charAt(0).toUpperCase() + text.slice(1) + (/[.!?]$/.test(text) ? '' : '.');
}

/** Runs a task while its button cannot be pressed again. */
export async function busy(button, task) {
  button.disabled = true;
  try {
    return await task();
  } finally {
    button.disabled = false;
  }
}
