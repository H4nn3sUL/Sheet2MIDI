# Sheet2MIDI

Sheet music to MIDI, on your own PC. One native executable, about 4.4 MB.
No bundled browser, no bundled Java, no account, no telemetry.

![Sheet2MIDI icon](docs/icon.png)

Drop a scan, a PDF or a MusicXML file on the window. Sheet2MIDI writes a
Standard MIDI file, and optionally WAV, MusicXML, MXL, MP3 or OGG.

- **MusicXML and MXL** are converted natively in milliseconds.
- **PNG, JPG, TIFF and PDF** are recognized with Audiveris, which Sheet2MIDI
  downloads once (85 MB, checksum verified) the first time you need it.
- **MIDI** files are copied and can be rendered to WAV by the built-in
  synthesizer.
- **MP3 and OGG** need a MuseScore installation you provide yourself.

## Download

Grab `Sheet2MIDI-<version>-win64.zip` from the
[releases](https://github.com/H4nn3sUL/Sheet2MIDI/releases) page, unpack it and
start `Sheet2MIDI.exe`. Windows 10 or later, 64-bit. No installer.

## Desktop app

The window has three areas:

- **Queue** (center): drop files or folders, or use *Select files*. Each entry
  shows its stage, a progress bar and the files it produced. Click a file chip
  to open it, or *Show in folder* to reveal it in Explorer.
- **Conversion** (left): extra formats, default tempo, transposition, PDF page
  selection (`1-3,5`) and, under *Advanced*, render resolution, staff spacing,
  timeout and margin cropping.
- **Engines** (left): Audiveris status with a one-click install, and the
  optional MuseScore path.

*Start* runs the queue, *Stop* cancels the running conversion, *Retry* repeats
a failed entry. Settings are saved automatically.

Five themes (Midnight, Ivory, Ocean, Forest, Rose) and 18 languages are in the
top bar. The labels shared with version 1 are translated in every language;
labels added in 2.0 are translated into German and shown in English otherwise.

## Command line

The same executable is a command line tool when you pass arguments:

```text
Sheet2MIDI song.musicxml --formats wav
Sheet2MIDI scan.pdf --pages 1-3 --formats wav,mxl --out C:\Music
Sheet2MIDI --install-audiveris
Sheet2MIDI scan.png --json
```

| Option | Meaning |
| --- | --- |
| `--out <dir>` | Output folder (default: current folder) |
| `--formats <list>` | Extra formats: `wav,musicxml,mxl,mp3,ogg` (MIDI is always written) |
| `--bpm <n>` | Tempo for scores without a marking (default 120) |
| `--override-bpm <n>` | Replace every tempo marking |
| `--transpose <n>` | Semitones, -24 to 24 |
| `--pages <ranges>` | PDF pages, e.g. `1-3,5` |
| `--dpi <n>` | PDF render resolution (default 300) |
| `--interline <px>` | Target staff spacing for recognition (default 18) |
| `--no-crop` | Keep white margins |
| `--timeout <s>` | Time limit per external step (default 600) |
| `--audiveris <dir>` | Audiveris folder containing `app\` and `runtime\` |
| `--musescore <exe>` | MuseScore executable for MP3/OGG |
| `--install-audiveris` | Download and install Audiveris 5.11.0 |
| `--json` | One JSON object per input |
| `--quiet` | No progress output |

Exit codes: `0` all converted, `1` at least one failure, `2` bad arguments.

## How recognition works

1. PDF pages are rendered with the built-in Windows PDF API.
2. Pages are cropped and scaled so the staff spacing suits Audiveris.
3. All pages go through **one** Audiveris session, so the Java startup cost is
   paid once per document.
4. Pages that produced no score are retried together at a higher resolution,
   up to three attempts.
5. The recognized pages are merged and converted to MIDI natively.

Recognition quality depends on the scan: straight pages at 300 DPI work best.
The speed of this step is the speed of Audiveris itself.

## Privacy

Nothing leaves the machine. The only network request Sheet2MIDI ever makes is
the optional Audiveris download, and only when you click *Install*. After that
the app works fully offline. Settings live in your user profile, engine files
in the per-user application data folder.

## Build from source

```text
cargo build --release
```

Rust 1.80 or newer. The release profile optimizes for size (link-time
optimization, single codegen unit, stripped symbols).

## License

MIT. See [LICENSE](LICENSE). Third-party components and their licenses are
listed in [THIRD_PARTY.md](THIRD_PARTY.md). Sheet2MIDI bundles none of them.
