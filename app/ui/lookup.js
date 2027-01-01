// The sentence, the clicked word and what the dictionaries say about it.

import { ask, find, make, sentence as asSentence, show } from './backend.js';
import { selectedText, showEntries } from './entries.js';
import { closeSuggestions, suggestFor } from './suggestions.js';

/**
 * What is on the page: `{ sentence, place, text, reading, root }`. `text` is a word that is not in the
 * sentence. With a `root` the entries are those of the root, and the word and its card stay the same.
 */
let view = {};
let before = [];
let sources = [];
let openPage;
/** Counts the lookups, so that a slow answer does not replace a newer one. */
let turn = 0;

const hasWord = () => view.place != null || view.text != null;
const target = () => view.text != null
  ? { text: view.text, place: null, reading: view.reading ?? null }
  : { text: view.sentence.text, place: view.place, reading: view.reading ?? null };

export function leaveForStart(open) { openPage = open; }

/** Says what is missing before the first lookup. */
async function showStart() {
  const status = await ask('status');
  const parts = !status.has_database
    ? ['Download the Arabic database first', 'Mujam needs it to take words apart. It is downloaded once and then works offline.', 'Open Dictionaries']
    : !status.dictionaries
      ? ['Add your dictionaries', 'Choose a folder with StarDict, DSL or MDX files. Without them you only see the dictionary form, the root and a short meaning.', 'Open Dictionaries']
      : null;
  find('start').hidden = !parts;
  if (parts) ['start-title', 'start-text', 'start-button'].forEach((id, i) => { find(id).textContent = parts[i]; });
  if (status.settings_error) show('problem', asSentence(status.settings_error));
}
find('start-button').addEventListener('click', () => openPage('dictionaries'));

/** Draws the page again, after the dictionaries or the colours have changed. */
export async function refresh() {
  await showStart();
  if (!view.sentence && view.text == null) return;
  if (view.sentence) view.sentence = await ask('read_sentence', { text: view.sentence.text });
  await draw();
}

/** Opens a text as the sentence. A single word is looked up at once. */
export async function openSentence(text) {
  const mine = ++turn;
  closeSuggestions();
  show('problem', '');
  // It stays there when the lookup fails, so it can be tried again.
  field.value = text;
  try {
    const sentence = await ask('read_sentence', { text });
    if (mine !== turn) return;
    if (!sentence.text) return;
    field.value = sentence.text;
    const places = sentence.pieces.flatMap((piece, place) => piece.is_word ? [place] : []);
    before = [];
    // A text without an Arabic word can still be a headword, in an English dictionary of Arabic.
    view = places.length
      ? { sentence, place: places.length === 1 ? places[0] : null }
      : { text: sentence.text };
    await draw();
    field.select();
  } catch (error) {
    if (mine === turn) show('problem', asSentence(error));
  }
}

function go(change) {
  before.push(view);
  view = { ...view, text: undefined, reading: undefined, root: undefined, ...change };
  return draw();
}

const lookUp = text => go({ place: null, text });

function back() {
  if (!before.length) return;
  view = before.pop();
  draw();
}

function drawSentence() {
  find('panel').hidden = !view.sentence;
  if (!view.sentence) return;
  find('sentence').replaceChildren(...view.sentence.pieces.map((piece, place) => piece.is_word
    ? make('button', {
      type: 'button',
      class: piece.has_entry ? 'has-entry' : null,
      'aria-pressed': String(view.place === place),
      onclick: () => go({ place }),
    }, piece.text)
    : piece.text));
}

function drawWord(word, hasEntries) {
  const reading = word?.readings[word.active];
  const shown = reading ? reading.lemma : word?.text ?? view.text;
  const line = [make('span', { class: 'lemma', dir: 'auto' }, shown)];
  if (reading?.parts) line.unshift(make('span', { class: 'parts' }, reading.parts));
  if (reading?.roots.length) {
    const roots = reading.roots.flatMap(root => [' ', make('button', { type: 'button', onclick: () => go({ text: view.text, reading: view.reading, root }) }, root)]);
    // The sign is a mirrored character: in text from right to left it would be drawn the other way round.
    line.push(make('span', { class: 'roots' }, make('span', { dir: 'ltr' }, '√'), ...roots));
  }
  if (reading) line.push(make('span', { class: 'label-text', dir: 'ltr', lang: 'en' }, reading.label));
  find('word-line').replaceChildren(...line);

  // The dictionaries give the meaning. The short one stands in for them.
  const meaning = reading?.gloss && `Short meaning: ${reading.gloss}`;
  find('word-note').textContent = hasEntries ? '' : [
    'No entry found', meaning,
  ].filter(Boolean).join('. ');

  const others = (word?.readings || []).filter(other => other !== reading);
  find('readings').replaceChildren(...(others.length ? [
    make('span', { dir: 'ltr', lang: 'en' }, 'Other readings'),
    ...others.map(other => make('button', {
      type: 'button',
      title: other.gloss,
      onclick: () => go({ text: view.text, reading: other.id }),
    }, other.lemma, ' ', make('small', { dir: 'ltr', lang: 'en' }, other.label))),
  ] : []));
}

async function draw() {
  const mine = ++turn;
  drawSentence();
  find('back').hidden = !before.length;
  find('saved').replaceChildren();
  show('problem', '');
  if (!hasWord()) {
    find('word').hidden = true;
    find('entries').replaceChildren();
    sources = [];
    return;
  }
  try {
    const isPlain = view.text != null && view.reading == null;
    const [found, list, ofRoot] = await Promise.all([
      isPlain ? ask('search', { text: view.text }) : ask('look_up_word', { target: target() }),
      ask('dictionaries'),
      view.root && ask('search', { text: view.root }),
    ]);
    if (mine !== turn) return;
    if (ofRoot) found.entries = ofRoot.entries;
    const names = new Map(list.dictionaries.map(one => [one.id, one.name]));
    drawWord(found.word, found.entries.length > 0);
    find('word').hidden = false;
    // A phrase or a word of another language makes no card of its own.
    find('save').disabled = !found.word;
    sources = showEntries(find('entries'), found.entries, { names, style: list.style }, {
      lookUp, save, key: shortcuts, problem: error => show('problem', asSentence(error)),
    });
    if (!found.word) for (const button of find('entries').querySelectorAll('header button')) button.hidden = true;
  } catch (error) {
    if (mine !== turn) return;
    find('word').hidden = true;
    find('entries').replaceChildren();
    sources = [];
    show('problem', asSentence(error));
  }
}

/** The dictionary for a card when the reader names none. One about the word goes before one about its root. */
const favourite = () => sources.find(source => source.fits) || sources[0];

/** Saves a card with the selected text, else with the text of the given dictionary. */
async function save(source) {
  const button = find('save');
  if (button.disabled || !hasWord()) return;
  const status = find('saved');
  const mine = turn;
  const selected = selectedText();
  const definition = selected || source?.text() || '';
  const buttons = [button, ...find('entries').querySelectorAll('header button')];
  for (const one of buttons) one.disabled = true;
  status.replaceChildren('Saving…');
  let answer;
  try {
    const sound = source?.sound() || null;
    const note = await ask('save_card', { card: { target: target(), definition, sound } });
    const what = selected ? 'the selected text' : source ? source.name : 'no definition';
    const open = make('button', {
      type: 'button',
      class: 'button button-quiet control',
      onclick: () => ask('show_card', { note }).catch(error => status.replaceChildren(asSentence(error))),
    }, 'Show in Anki');
    answer = [`Saved with ${what}.`, ' ', open];
  } catch (error) {
    answer = [make('span', { class: 'problem' }, asSentence(error))];
  }
  for (const one of buttons) one.disabled = false;
  if (mine === turn) status.replaceChildren(...answer);
}

const field = find('text');
find('ask').addEventListener('submit', event => {
  event.preventDefault();
  openSentence(field.value);
});
// A line break in the field would be of no use, because a sentence is one line.
field.addEventListener('keydown', event => {
  if (event.key === 'Enter' && !event.isComposing && !event.defaultPrevented) {
    event.preventDefault();
    openSentence(field.value);
  }
});
suggestFor(field, openSentence);
// The button must not take the selection away before `save` has read it.
find('save').addEventListener('mousedown', event => event.preventDefault());
find('save').addEventListener('click', () => save(favourite()));
find('back').addEventListener('click', back);

function shortcuts(event) {
  if (find('look-up').hidden) return;
  const withControl = event.ctrlKey && !event.altKey && !event.shiftKey;
  if (withControl && event.code === 'KeyS') {
    event.preventDefault();
    save(favourite());
  } else if (withControl && event.code === 'KeyL') {
    event.preventDefault();
    field.focus();
    field.select();
  } else if (event.altKey && event.key === 'ArrowLeft') {
    event.preventDefault();
    back();
  }
}
document.addEventListener('keydown', shortcuts);
document.addEventListener('mouseup', event => { if (event.button === 3) back(); });
