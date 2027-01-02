<h1>
  <picture>
    <source media="(max-width: 600px)" srcset="assets/header-small.svg">
    <img src="assets/header.svg" alt="mujam" width="100%">
  </picture>
</h1>

An Arabic dictionary for Linux and Windows. Paste a sentence, click a word, and read its dictionary form, its root and the
entries in your own dictionaries. Then save the word with its sentence to Anki.

**[Download](https://github.com/mandjelic/mujam/releases/latest)** |
[First start](#first-start) | [Anki](#anki) | [Videos](#videos) | [Build it yourself](#build-it-yourself)

<p><picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="assets/window-small-dark.png">
  <source media="(max-width: 600px)" srcset="assets/window-small-light.png">
  <source media="(prefers-color-scheme: dark)" srcset="assets/window-dark.png">
  <img src="assets/window-light.png" width="100%" alt="The window of Mujam. In the sentence ذهب الطلاب إلى المكتبة the word الطلاب is chosen. Beside it are its dictionary form طالِب, its root طلب and the entries of two dictionaries, each with a button that saves it to Anki.">
</picture></p>

<sub>The entries in the picture are short examples, written for it.</sub>

## How it works

<p><picture>
  <source media="(max-width: 600px)" srcset="assets/steps-small.svg">
  <img src="assets/steps.svg" width="100%" alt="Three steps. Paste a sentence: ذهب الطلاب إلى المكتبة. Click a word: الطلاب leads to طالِب with the root طلب. Save a card to Anki, with the sentence, the word and its meaning, student.">
</picture></p>

An Arabic word in a text is seldom spelled as in a dictionary. Mujam takes it apart, finds the form that your dictionaries
have, and shows their entries. When a word can be read in more than one way, you choose the reading.

- **Your dictionaries:** it reads StarDict, DSL and MDX files. You choose which ones are used, and in which order.
- **Free dictionaries:** no files of your own yet? Download some in the program, for beginners or for classical Arabic.
- **Tabs:** click a word with the scroll wheel, or right-click it and choose **Open word in new tab**. What you are reading
  stays open.
- **History:** your sentences and the words that you clicked in them stay in the side panel.
- **Offline:** after the downloads that you ask for, it needs no internet.
- **Light and dark:** it follows your system, or your choice under Settings.

## Install

Get the file for your system from the [newest release](https://github.com/mandjelic/mujam/releases/latest). On Linux, run the
command in the folder with the file.

| System | How |
| --- | --- |
| Windows | Open `Mujam_…_x64-setup.exe` |
| Arch Linux | `sudo pacman -U ./mujam-*.pkg.tar.zst` |
| Debian 12, Ubuntu 22.04 or newer | `sudo apt install ./Mujam_*_amd64.deb` |
| Fedora | `sudo dnf install ./Mujam-*.x86_64.rpm` |
| Other Linux systems | `chmod +x Mujam_*.AppImage && ./Mujam_*.AppImage` |

The setup for Windows is not signed, so Windows may warn you. Each file has a `.sha256` file to check the download with.

## First start

1. Open **Dictionaries** in the toolbar and download the Arabic database (40 MB). Mujam needs it to take words apart.
2. Add the folder with your dictionaries, or download a free set:

   | Set | Dictionaries | Size |
   | --- | --- | --- |
   | For beginners | Wiktionary and Salmoné, Arabic to English | 8 MB |
   | Classical Arabic to English | Lane’s Lexicon | 25 MB |
   | Classical Arabic in Arabic | Eight, among them Lisan al-Arab and Taj al-Arus | 33 MB |

3. Paste a sentence and click a word.

The free sets and the add-on for videos are downloaded with the program curl, which Windows and most Linux systems have.

| Key | What it does |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>L</kbd> | Go to the field for the sentence |
| <kbd>Ctrl</kbd> + <kbd>S</kbd> | Save the word to Anki |
| <kbd>Alt</kbd> + <kbd>←</kbd> or <kbd>→</kbd> | Go back or forward |
| <kbd>Ctrl</kbd> + <kbd>T</kbd> or <kbd>W</kbd> | Open or close a tab |
| <kbd>Ctrl</kbd> + <kbd>Tab</kbd> | Go to the next tab |

## Anki

Install the add-on [AnkiConnect](https://ankiweb.net/shared/info/2055492159) and keep Anki open. Press **+** at an entry to save
it with the word and its sentence. To save only a part of an entry, select that text first. Mujam makes the deck and the note
type with the first card.

## Videos

Mujam can open the subtitles of [mpv](https://mpv.io) 0.41 or newer. Set it up under **Settings**. The add-on
[mpvacious](https://github.com/Ajatt-Tools/mpvacious) then also puts the voice and a picture on the card.

## Build it yourself

Install [Rust](https://rustup.rs) and, on Linux, `libwebkit2gtk-4.1-dev`. Then run this in the folder of the project:

```sh
cargo run --release -p mujam --features custom-protocol
```

## Credits

- [mpvacious](https://github.com/Ajatt-Tools/mpvacious), which puts the voice and picture of a video on a card, was created by
  [Tatsumoto](https://github.com/tatsumoto-ren) ([website](https://tatsumoto.neocities.org/)). Thank you!
- The Arabic database comes from [CAMeL Lab](https://github.com/CAMeL-Lab/camel-tools-data). Mujam takes words apart in the
  same way as their [CAMeL Tools](https://github.com/CAMeL-Lab/camel_tools).
- Mujam takes over from [gd-arabic](https://github.com/mandjelic/gd-arabic), which does the same inside GoldenDict.

## Licence

Mujam is free software under the [AGPL v3](LICENSE). Files copied from gd-arabic stay under the GPL v3 or later. The Arabic
database is under the GPL v2 and is no part of the program: each user downloads it from its makers.
