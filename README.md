# mujam

An Arabic dictionary for Linux and Windows. Paste a sentence, click a word, and read its dictionary form, its root and the
entries in your own dictionaries. Then save the word with its sentence to Anki. In development: there is nothing to install
yet.

- **Your dictionaries:** StarDict, DSL and MDX files. Choose the folder they are in. If you have none
  yet, download free ones under Dictionaries: Wiktionary and Salmoné for beginners, or larger ones for classical Arabic.
- **Anki:** needs Anki with the add-on [AnkiConnect](https://ankiweb.net/shared/info/2055492159). Mujam makes the deck and
  the note type with the first card. Select text in an entry to save only that.
- **Videos:** Mujam can open the subtitles of [mpv](https://mpv.io) 0.41 or newer. Set it up under Settings. The add-on
  [mpvacious](https://github.com/Ajatt-Tools/mpvacious) then also puts the voice and a picture on the card.
- **Offline:** only the Arabic database, the free dictionaries and mpvacious are downloaded, once each and when you ask for
  them. The last two need the program curl, which Windows and most Linux systems have.

To try it from the source, install [Rust](https://rustup.rs) and, on Linux, `libwebkit2gtk-4.1-dev`:

```sh
cargo run --release -p mujam --features custom-protocol
```

Mujam takes over from [gd-arabic](https://github.com/mandjelic/gd-arabic), which does the same inside GoldenDict.

## Credits

[mpvacious](https://github.com/Ajatt-Tools/mpvacious), which puts the voice and picture of a video on a card, was
created by [Tatsumoto](https://github.com/tatsumoto-ren) ([website](https://tatsumoto.neocities.org/)). Thank you!
