// Headwords that begin with the word in the field.

import { ask, find, make } from './backend.js';

const list = find('suggestions');
let field;
let choose;
let marked = -1;
/** Counts the questions, so that a late answer does not open the list again. */
let turn = 0;

export function closeSuggestions() {
  turn += 1;
  marked = -1;
  list.hidden = true;
  field.setAttribute('aria-expanded', 'false');
  field.removeAttribute('aria-activedescendant');
}

function mark(place) {
  marked = place;
  Array.from(list.children).forEach((item, at) => item.setAttribute('aria-selected', String(at === place)));
  if (place < 0) field.removeAttribute('aria-activedescendant');
  else field.setAttribute('aria-activedescendant', list.children[place].id);
}

async function update() {
  closeSuggestions();
  const mine = turn;
  const text = field.value.trim();
  // Longer texts are sentences. One letter begins too many words.
  if (text.length < 2 || /\s/.test(text)) return;
  const words = await ask('suggest', { start: text }).catch(() => []);
  if (mine !== turn || !words.length || document.activeElement !== field) return;
  list.replaceChildren(...words.map((word, at) => make('li', {
    id: `suggestion-${at}`, role: 'option', dir: 'auto', 'aria-selected': 'false',
    // The field keeps the focus.
    onmousedown: event => event.preventDefault(),
    onclick: () => choose(word),
  }, word)));
  list.hidden = false;
  field.setAttribute('aria-expanded', 'true');
}

/** Shows the list under a field. `open(text)` is called with the word that the reader chooses. */
export function suggestFor(input, open) {
  field = input;
  choose = open;
  field.addEventListener('input', update);
  field.addEventListener('blur', closeSuggestions);
  field.addEventListener('keydown', event => {
    if (list.hidden || event.isComposing) return;
    const count = list.children.length;
    if (event.key === 'ArrowDown') mark(marked + 1 < count ? marked + 1 : -1);
    else if (event.key === 'ArrowUp') mark(marked < 0 ? count - 1 : marked - 1);
    else if (event.key === 'Escape') closeSuggestions();
    else if (event.key === 'Enter' && marked >= 0) choose(list.children[marked].textContent);
    else return;
    event.preventDefault();
  }, { capture: true });
}
