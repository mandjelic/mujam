// The words that were looked up, in the panel on the right. The web view keeps them until the next start.

import { find, make } from './backend.js';

const WORDS = 'history';
const IS_CLOSED = 'history-closed';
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

function setClosed(isClosed) {
  find('history').hidden = isClosed;
  find('history-toggle').setAttribute('aria-pressed', String(!isClosed));
}
find('history-toggle').addEventListener('click', () => {
  const isClosed = !find('history').hidden;
  setClosed(isClosed);
  localStorage.setItem(IS_CLOSED, JSON.stringify(isClosed));
});
find('history-clear').addEventListener('click', () => {
  past = [];
  localStorage.removeItem(WORDS);
  draw();
});
setClosed(kept(IS_CLOSED) === true);
draw();
