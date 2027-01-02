// The row of tabs. Each tab has a word or a sentence of its own, and its own way back. They last until the program ends.

import { find, letterOf, make } from './backend.js';

const row = find('tab-list');
/** `{ kept, element, button }`. `kept` is what the page needs to show the tab again. The tab on the page has none. */
const tabs = [];
let current;
let page;

function draw() {
  // With a single tab there is nothing to choose.
  find('tabs').hidden = tabs.length < 2;
  for (const { element, button } of tabs) {
    const isHere = button === current.button;
    element.classList.toggle('is-here', isHere);
    button.setAttribute('aria-selected', String(isHere));
    button.tabIndex = isHere ? 0 : -1;
  }
  current.element.scrollIntoView({ block: 'nearest', inline: 'nearest' });
}

/** Names a tab, or the one on the page. */
export function nameTab(name, { button } = current) {
  button.textContent = name || 'New tab';
  button.title = name || '';
}

/** Puts a tab at the end of the row, behind the page. An empty one keeps nothing. */
export function addTab(name = '', kept = {}) {
  const button = make('button', { type: 'button', role: 'tab', dir: 'auto', 'aria-controls': 'look-up', onclick: () => choose(tab) });
  const element = make('div', {
    class: 'tab',
    role: 'presentation',
    onmousedown: event => { if (event.button === 1) event.preventDefault(); },
    onauxclick: event => { if (event.button === 1) close(tab); },
  }, button, make('button', {
    type: 'button', class: 'tab-close', tabindex: -1, 'aria-label': 'Close tab', title: 'Close (Ctrl+W)', onclick: () => close(tab),
  }, find('close-icon').content.cloneNode(true)));
  const tab = { kept, element, button };
  nameTab(name, tab);
  tabs.push(tab);
  row.append(element);
  if (current) draw();
  return tab;
}

function enter(tab) {
  current = tab;
  const { kept } = tab;
  tab.kept = null;
  draw();
  page.enter(kept);
}

function choose(tab) {
  if (tab === current) return;
  current.kept = page.leave();
  enter(tab);
}

/** The tab at the right takes the place of a closed one, or else the one at the left. The last one leaves an empty tab. */
function close(tab) {
  const at = tabs.indexOf(tab);
  const hasFocus = tab.element.contains(document.activeElement);
  tabs.splice(at, 1);
  tab.element.remove();
  if (!tabs.length) addTab();
  if (tab === current) enter(tabs[at] || tabs.at(-1));
  else draw();
  if (hasFocus) current.button.focus();
}

/** Goes so many tabs to the right, and from the end of the row to its beginning. */
const step = by => choose(tabs.at((tabs.indexOf(current) + by) % tabs.length));

const openEmpty = () => choose(addTab());

/** Does what a key does with the tabs. */
export function tabKey(event) {
  if (!event.ctrlKey || event.altKey) return;
  if (event.code === 'Tab') step(event.shiftKey ? -1 : 1);
  else if (event.shiftKey) return;
  else if (event.key === 'PageDown') step(1);
  else if (event.key === 'PageUp') step(-1);
  else if (letterOf(event) === 't') openEmpty();
  else if (letterOf(event) === 'w') close(current);
  else return;
  event.preventDefault();
}

/** `leave()` gives what a tab has to keep when the reader goes to another one, and `enter(kept)` puts that on the page. */
export function showTabsWith(handle) { page = handle; }

find('tab-new').addEventListener('click', openEmpty);
// Only a wheel that turns to the side moves the row by itself.
row.addEventListener('wheel', event => { if (!event.deltaX) row.scrollLeft += event.deltaY; }, { passive: true });
row.addEventListener('keydown', event => {
  if (event.ctrlKey || event.altKey || event.shiftKey) return;
  if (event.key === 'ArrowRight') step(1);
  else if (event.key === 'ArrowLeft') step(-1);
  else if (event.key === 'Delete') close(current);
  else return;
  event.preventDefault();
  current.button.focus();
});
current = addTab('', null);
draw();
