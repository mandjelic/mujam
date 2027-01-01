import { ask, find, listen } from './backend.js';
import { openDictionaries } from './dictionaries.js';
import { leaveForStart, openSentence, refresh } from './lookup.js';
import { listFound } from './panel.js';
import { openSettings } from './settings.js';

// The colours of the entries are fitted to the theme when they are drawn.
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
  if (!find('look-up').hidden) refresh();
});

const tabs = document.querySelectorAll('.toolbar [data-page]');
const opened = { 'look-up': refresh, dictionaries: openDictionaries, settings: openSettings };

export function openPage(name) {
  for (const page of document.querySelectorAll('.page')) page.hidden = page.id !== name;
  for (const tab of tabs) {
    if (tab.dataset.page === name) tab.setAttribute('aria-current', 'page');
    else tab.removeAttribute('aria-current');
  }
  // From the other pages it leads to the words.
  find('back').disabled = false;
  find('forward').disabled = true;
  find('pages').scrollTop = 0;
  // It leads to places on the page of the words, which is drawn again on the way back.
  listFound([]);
  opened[name]();
}
for (const tab of tabs) {
  // A second click closes the page again.
  tab.addEventListener('click', () => openPage(tab.hasAttribute('aria-current') ? 'look-up' : tab.dataset.page));
}
leaveForStart(openPage);

// The command line or mpv has sent a sentence, before or after this page was ready.
async function arrived() {
  const text = await ask('arrived_sentence');
  if (!text) return false;
  await openSentence(text);
  return true;
}
listen('sentence', arrived);
listen('dictionaries-changed', () => { if (!find('look-up').hidden) refresh(); });
if (!await arrived()) {
  refresh();
  find('text').focus();
}
