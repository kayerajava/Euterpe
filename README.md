# Euterpe

![Euterpe with a beat on its steps, chords in the piano roll, the list of instruments, a whole song on the timeline and the mixer](docs/readme.png)

Euterpe is a small music studio for Windows. You click a beat together, write the notes, draw the patterns into a song and export it as a WAV file. It has four views and keeps everything else out of your way.

It opens with a demo song, so press Space and listen first.

## What it does

- **Beat.** Sixteen steps for each bar and drum. Drag to paint several, hold Ctrl and scroll to make one louder or softer, and add swing.
- **Notes.** A piano roll that marks the notes of your key. It can draw triads, seventh chords, fifths and octaves with one click.
- **Song.** Draw patterns onto a timeline. A longer clip repeats its pattern.
- **Mix.** Volume, pan, equalizer, filter, drive, compressor, chorus, delay and reverb for every sound. The kick can duck the others.
- **55 instruments.** Drums, basses, pianos, guitars, bells, leads, pads, strings and effects. Euterpe computes all of them while they play, so no recordings are included and none need a license.
- **Your own sounds.** Drop a WAV, MP3, FLAC, OGG or SF2 file on the window.
- **Recording.** Play on the computer keyboard and the notes land in the pattern.
- **Themes.** It follows the light or dark mode of Windows, or you pick one of six themes.
- **Discord.** It can show on your profile that you are making music. This is off until you turn it on in the menu of the song, and the name of the song is a separate option.

There are no VST plugins, no MIDI devices and no recording from a microphone yet.

## Install

Get `Euterpe-<version>-setup.exe` from the [latest release](https://github.com/kayerajava/Euterpe/releases/latest) and run it. It installs for your user only and needs no administrator. You can remove it in the Windows settings like any other program.

The setup is not signed yet, so Windows may warn you. Choose **More info** and then **Run anyway**.

## Shortcuts

| Keys | Action |
| --- | --- |
| Space | Play or stop |
| Ctrl 1 to Ctrl 4 | Beat, Notes, Song, Mix |
| Z to M, Q to I | Play the picked sound like a piano |
| Ctrl L | Show all sounds |
| Ctrl B | Show or hide the knobs |
| Ctrl Z, Ctrl Y | Undo, redo |
| Ctrl D | Repeat the picked notes behind themselves |
| Up, Down | Move the picked notes by a half step, with Shift by an octave |
| Ctrl E | Export as WAV |

Drag a knob up or down to turn it, hold Shift to turn it slowly, and double click to set it back. The right mouse button erases notes, steps and clips, and opens a menu on sounds and patterns.

## Build it

You need Git and [Rust](https://rustup.rs). On Windows, Rust also needs the C++ build tools of Visual Studio, and its installer offers to get them for you. The first build takes several minutes. So far Euterpe has only been tested on Windows.

```sh
git clone https://github.com/kayerajava/Euterpe.git
cd Euterpe
cargo run --release
```

`engine` holds everything that makes sound and knows nothing about the window. `src` is the window, made with [GPUI](https://www.gpui.rs). `cargo test --workspace` runs the tests, which check among other things that every instrument is in tune.

A new version in `Cargo.toml` on `master` becomes a release: GitHub runs the tests, builds the setup, tries it and publishes it.

Settings are in `%APPDATA%\Euterpe`. Unsaved work is kept there too and comes back after a crash.

## License and credits

Euterpe is under the [MIT License](LICENSE). The music you make with it is yours.

The font is [Inter](https://github.com/rsms/inter), under the [SIL Open Font License](assets/fonts/OFL.txt). The icons are from the [Solar icon set](https://www.figma.com/community/file/1166831539721848736) by 480 Design, licensed under CC BY 4.0, some of them changed.

Euterpe is not affiliated with Discord.
