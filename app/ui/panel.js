// The side panel: the dictionaries that have the word on the page, and the words that were looked up. The web view
// keeps those words, and whether the panel is open, until the next start.

import { find, make } from './backend.js';

const WORDS = 'history';
const IS_OPEN = 'side-open';
const MOST = 300;

/** What the web view has kept under a name. A damaged value counts as none. */
function kept(name) {
  try {
    return JSON.parse(localStorage.getItem(name));
  } catch {
    return null;
  }
}

/** The newest first: `{ label, sentence, place, text, reading }`, where `sentence` is a text. */
let past = [kept(WORDS)].flat().filter(one => typeof one?.label === 'string');
let current = '';
let open = () => {};

function draw() {
  find('history-empty').hidden = past.length > 0;
  find('history-clear').hidden = !past.length;
  find('history-list').replaceChildren(...past.map(one => make('li', {}, make('button', {
    type: 'button',
    dir: 'auto',
    title: one.sentence,
    'aria-current': one.label === current && 'true',
    onclick: () => open(one),
  }, one.label))));
}

/** Puts a word at the top of the list. It stands there once, with the sentence it was last seen in. */
export function remember(one) {
  past = [one, ...past.filter(other => other.label !== one.label)].slice(0, MOST);
  localStorage.setItem(WORDS, JSON.stringify(past));
  markPast(one.label);
}

/** Marks the word that is on the page. */
export function markPast(label) {
  current = label;
  draw();
}

/** `open(one)` is called with the word that the reader clicks. */
export function openPastWith(handle) { open = handle; }

/** Lists dictionaries, each with its name and the element to which a click leads. */
export function listFound(sections) {
  find('found').hidden = !sections.length;
  find('found-list').replaceChildren(...sections.map(([element, name]) => make('li', {}, make('button', {
    type: 'button',
    dir: 'auto',
    title: name,
    onclick: () => {
      // One near the end cannot come to the top, so its name is marked.
      for (const [other] of sections) other.classList.toggle('chosen', other === element);
      element.scrollIntoView();
    },
  }, name))));
}

function setOpen(isOpen) {
  find('side').hidden = !isOpen;
  find('side-toggle').setAttribute('aria-expanded', String(isOpen));
}
find('side-toggle').addEventListener('click', () => {
  const isOpen = find('side').hidden;
  setOpen(isOpen);
  localStorage.setItem(IS_OPEN, JSON.stringify(isOpen));
});
find('history-clear').addEventListener('click', () => {
  past = [];
  localStorage.removeItem(WORDS);
  draw();
});
setOpen(kept(IS_OPEN) === true);
draw();
