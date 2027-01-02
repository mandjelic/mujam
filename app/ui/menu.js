// What the mouse does on a word, and the small menu of its right button.

import { find, make } from './backend.js';

const menu = find('menu');
/** What had the focus before the menu. */
let from;

export function closeMenu() { menu.hidden = true; }

/** Closes it after a choice or a key, which leave the focus where it was. */
function leaveMenu() {
  closeMenu();
  from?.focus({ preventScroll: true });
}

/** Opens the menu of a word at a point of the window. `open(true)` opens the word in a new tab. */
export function openMenu(word, open, x, y) {
  const item = (name, act) => make('button', {
    type: 'button', role: 'menuitem', tabindex: -1,
    onclick: () => {
      leaveMenu();
      act();
    },
  }, name);
  if (menu.hidden) from = document.activeElement;
  menu.replaceChildren(
    item(`Open ${/\s/.test(word) ? 'text' : 'word'} in new tab`, () => open(true)),
    // The menu of the web view, whose place this one takes, has it too.
    item('Copy', () => navigator.clipboard.writeText(word)),
  );
  menu.hidden = false;
  const { width, height } = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(0, Math.min(x, innerWidth - width))}px`;
  menu.style.top = `${Math.max(0, Math.min(y, innerHeight - height))}px`;
  menu.focus({ preventScroll: true });
}

/**
 * What an element does that is a word. `open(isNewTab)` looks it up: in a new tab after a click with the middle button or
 * with Ctrl, after Ctrl+Enter, and from the menu.
 */
export const wordEvents = (word, open) => ({
  onclick: event => open(event.ctrlKey),
  // No web view makes a click out of this key, and that of Linux does not give the menu key to the page.
  onkeydown: event => {
    if (event.key !== 'Enter' || !event.ctrlKey) return;
    event.preventDefault();
    open(true);
  },
  // On Windows the page would begin to scroll with the mouse, and there would be no click.
  onmousedown: event => { if (event.button === 1) event.preventDefault(); },
  onauxclick: event => { if (event.button === 1) open(true); },
  oncontextmenu: event => {
    event.preventDefault();
    openMenu(word, open, event.clientX, event.clientY);
  },
});

/**
 * WebKitGTK pastes what was selected last into the field that has the focus, also when the middle button comes up over
 * something else. The focus stays in the field, because `onmousedown` above keeps it there.
 */
export function keepPasteAway(event) {
  if (event.button === 1 && !event.target.closest?.('input, textarea')) event.preventDefault();
}
document.addEventListener('mouseup', keepPasteAway);

menu.addEventListener('keydown', event => {
  const items = Array.from(menu.children);
  const at = items.indexOf(document.activeElement);
  if (event.key === 'ArrowDown') items[(at + 1) % items.length].focus();
  else if (event.key === 'ArrowUp') items.at(at < 1 ? -1 : at - 1).focus();
  else if (event.key === 'Escape' || (event.key === 'Tab' && !event.ctrlKey)) leaveMenu();
  else return;
  event.preventDefault();
  event.stopPropagation();
});
menu.addEventListener('contextmenu', event => event.preventDefault());
// It closes as soon as the reader does anything else. A click in an entry takes the focus away.
menu.addEventListener('focusout', event => { if (!menu.contains(event.relatedTarget)) closeMenu(); });
document.addEventListener('mousedown', event => { if (!menu.contains(event.target)) closeMenu(); }, { capture: true });
document.addEventListener('scroll', closeMenu, { capture: true });
addEventListener('resize', closeMenu);
