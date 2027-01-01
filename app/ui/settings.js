// The colours of the window, Anki and the subtitles of mpv.

import { ask, busy, find, make, sentence, show } from './backend.js';

const MAIN = { deck: 'Deck', model: 'Note type', tags: 'Tags, with a space between them', connect_port: 'Port of AnkiConnect' };
const FIELDS = {
  word: 'Word', sentence: 'Sentence', gloss: 'Short meaning', definition: 'Definition', root: 'Root', info: 'Word class and parts', audio: 'Pronunciation',
};
let current;

const input = (key, label) => make('label', { for: `anki-${key}` }, label,
  make('input', { id: `anki-${key}`, class: 'input', autocomplete: 'off', spellcheck: 'false', dir: 'auto' }));
find('anki-main').append(...Object.entries(MAIN).map(([key, label]) => input(key, label)));
find('anki-fields').append(...Object.entries(FIELDS).map(([key, label]) => input(key, label)));
find('anki-connect_port').type = 'number';
find('anki-connect_port').min = 1;
find('anki-connect_port').max = 65535;

export async function openSettings() {
  show('anki-problem', '');
  find('anki-note').textContent = '';
  try {
    current = await ask('settings');
  } catch (error) {
    show('anki-problem', sentence(error));
    return;
  }
  for (const key of [...Object.keys(MAIN), ...Object.keys(FIELDS)]) {
    const value = current.anki[key];
    find(`anki-${key}`).value = Array.isArray(value) ? value.join(' ') : value;
  }
  find('allow_duplicate').checked = current.anki.allow_duplicate;
  find('theme').value = current.window.theme;
  await checkVideo();
}

find('theme').addEventListener('change', async event => {
  show('theme-problem', '');
  try {
    await ask('set_theme', { theme: event.target.value });
  } catch (error) {
    show('theme-problem', sentence(error));
  }
});

async function saveSettings() {
  const anki = { ...current.anki, allow_duplicate: find('allow_duplicate').checked };
  for (const key of ['deck', 'model', ...Object.keys(FIELDS)]) anki[key] = find(`anki-${key}`).value;
  anki.tags = find('anki-tags').value.split(/\s+/).filter(Boolean);
  anki.connect_port = Number(find('anki-connect_port').value);
  const settings = { ...current, anki };
  await ask('save_settings', { settings });
  current = settings;
}

const STATES = { ready: 'is ready', created: 'was created', missing: 'is missing' };

async function withForm(button, work) {
  show('anki-problem', '');
  find('anki-note').textContent = '';
  await busy(button, async () => {
    try {
      await saveSettings();
      find('anki-note').textContent = await work();
    } catch (error) {
      show('anki-problem', sentence(error));
    }
  });
}
find('anki-form').addEventListener('input', () => { find('anki-note').textContent = 'These changes are not saved yet.'; });
find('anki-form').addEventListener('submit', event => {
  event.preventDefault();
  withForm(event.submitter, async () => 'The settings are saved.');
});
find('prepare-anki').addEventListener('click', event => withForm(event.currentTarget, async () => {
  const { deck, model } = await ask('prepare_anki', { create: true });
  return `The deck ${STATES[deck]}. The note type ${STATES[model]}.`;
}));

async function checkVideo() {
  try {
    const checks = await ask('check_video');
    find('video-checks').replaceChildren(...checks.map(({ name, ok, advice }) => make('li', {},
      make('span', { class: ok ? 'mark' : 'mark bad' }, ok ? 'Ready' : 'Not ready'),
      make('span', { class: 'name' }, name, ...(advice ? [make('small', {}, `${advice}.`)] : [])))));
  } catch (error) {
    show('video-problem', sentence(error));
  }
}

/** Shows first what a command would change, and runs it when the reader agrees. */
async function plan(button, command, details, title, go, done) {
  show('video-problem', '');
  find('video-note').textContent = '';
  find('video-plan').hidden = true;
  await busy(button, async () => {
    try {
      const steps = await ask(command, { ...details, preview: true });
      find('video-plan-title').textContent = title;
      find('video-steps').replaceChildren(...steps.map(step => make('li', {}, step)));
      find('video-go').textContent = go;
      find('video-plan').hidden = false;
      find('video-plan').scrollIntoView({ block: 'nearest' });
      find('video-go').onclick = event => busy(event.currentTarget, async () => {
        try {
          await ask(command, { ...details, preview: false });
          find('video-note').textContent = done;
        } catch (error) {
          show('video-problem', sentence(error));
        }
        find('video-plan').hidden = true;
        await checkVideo();
      });
    } catch (error) {
      show('video-problem', sentence(error));
    }
  });
}
find('video-set-up').addEventListener('click', event => plan(event.currentTarget, 'set_up_video',
  { activate: find('activate').checked }, 'Close mpv first. This will be done:', 'Make these changes',
  'The subtitles are set up. Each subtitle now opens here, and Arabic ones are picked first. To stop that in mpv, press a and then t.'));
find('video-undo').addEventListener('click', event => plan(event.currentTarget, 'undo_video', {},
  'Close mpv first. This will be undone:', 'Undo these changes', 'The set-up is undone. mpv itself is still installed.'));
find('video-check').addEventListener('click', event => busy(event.currentTarget, checkVideo));
find('video-cancel').addEventListener('click', () => { find('video-plan').hidden = true; });
