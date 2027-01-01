import { ask, find, listen } from './backend.js';
import { openDictionaries } from './dictionaries.js';
import { leaveForStart, openSentence, refresh } from './lookup.js';
import { openSettings } from './settings.js';

const dark = matchMedia('(prefers-color-scheme: dark)');
const setTheme = () => {
  document.documentElement.dataset.theme = dark.matches ? 'dark' : 'light';
};
setTheme();
dark.addEventListener('change', () => { setTheme(); refresh(); });

const opened = { 'look-up': refresh, dictionaries: openDictionaries, settings: openSettings };

export function openPage(name) {
  for (const page of document.querySelectorAll('.page')) page.hidden = page.id !== name;
  for (const tab of document.querySelectorAll('.tab')) {
    if (tab.dataset.page === name) tab.setAttribute('aria-current', 'page');
    else tab.removeAttribute('aria-current');
  }
  opened[name]();
}
for (const tab of document.querySelectorAll('.tab')) {
  tab.addEventListener('click', () => openPage(tab.dataset.page));
}
leaveForStart(openPage);

// The command line or mpv has sent a sentence, before or after this page was ready.
async function arrived() {
  const text = await ask('arrived_sentence');
  if (!text) return false;
  openPage('look-up');
  await openSentence(text);
  return true;
}
listen('sentence', arrived);
listen('dictionaries-changed', () => { if (!find('look-up').hidden) refresh(); });
if (!await arrived()) {
  refresh();
  find('text').focus();
}
