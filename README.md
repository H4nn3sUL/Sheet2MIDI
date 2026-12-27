<p align="center">
  <img src="docs/studio.svg" alt="Sheet2MIDI – from score to MIDI" width="100%">
</p>

<p align="center">
  <a href="https://github.com/H4nn3sUL/Sheet2MIDI/releases">Releases</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#development">Development</a> ·
  <a href="THIRD_PARTY.md">Third-party notices</a>
</p>

Sheet2MIDI is a local Windows desktop studio for converting sheet music images and PDFs into MIDI. Built with Tauri 2 and Rust, it uses Audiveris for optical music recognition and MuseScore as a fallback for complex notation.

## Languages

The interface supports 18 languages: English, German, Spanish, French, Italian,
Portuguese, Russian, Simplified Chinese, Japanese, Korean, Arabic, Dutch, Polish,
Turkish, Ukrainian, Hindi, Indonesian and Vietnamese. Choose a language in the
top bar. The selection is saved locally, and Arabic uses a right-to-left layout.
Engine logs, operating-system dialogs and unrecognized technical errors may
remain in their original language or English.

## Features

* Drag and drop PNG, JPEG, TIFF and PDF files into a sequential queue.
* Automatic image scaling, staff spacing estimation and OMR retries.
* Per-file progress, approximate remaining time and a quieter basic view.
* Five selectable color themes, with Midnight as the default.
* A detailed view for process logs, plus a clear-finished queue action.
* Set a default tempo or override BPM, transpose by semitones and select PDF pages.
* Export MIDI and optionally MusicXML, MXL, WAV, MP3 or OGG.
* Inspect scaled inputs, available Audiveris binary images and process logs.
* Keep conversion data on your computer. Browse to installed engine files or folders in settings.

<p align="center"><img src="docs/workflow.svg" alt="Illustration of conversion options and output formats" width="90%"></p>
<p align="center"><sub>Illustration of the export workspace.</sub></p>

## Quick start

1. Open [Releases](https://github.com/H4nn3sUL/Sheet2MIDI/releases).
2. Download the Windows portable package when available and extract it to a writable folder.
3. Start `Sheet2MIDI.exe`, choose a language, select your export options and add a score.
4. Find results in `output/` and diagnostics in `runs/`.

The portable build includes the required runtimes. Source builds require the engine assets described below.

## How it works

The app renders PDF pages, estimates staff spacing and prepares images for Audiveris. It combines recognized MusicXML pages, applies tempo and transposition settings, then exports supported scores in Rust. Complex notation uses the bundled MuseScore fallback. Additional audio and compressed MusicXML exports also use MuseScore. A configured MuseScore path can point to its executable or install folder.

OMR accuracy depends on scan quality. The app now retries with distinct scale targets and labels low resolution only when Audiveris reports a measured interline below 12 pixels. Check results for missed notes, tempo markings and cross-page ties. Page merging matches parts by name and order. The fixed WebView2 runtime in portable builds requires periodic updates.

Pages with no usable notation are skipped so they do not stop the rest of a PDF. MuseScore fallback exports with factory settings and ignores recoverable score warnings. This helps with imperfect OMR output but cannot guarantee accurate recognition for every scan.

If MuseScore is missing, open Settings and choose the MuseScore executable or
its installation folder. The app checks common Windows install locations too.
Otherwise download MuseScore Studio from [musescore.org/download](https://musescore.org/download),
install it, then use **Find installed tools** or **Browse** and save Settings.

## Development

Requirements include Windows x64, Rust with the MSVC toolchain, Node.js for fixture generation, and the engine assets. Install Audiveris and MuseScore locally and make `pdftoppm` available before preparing assets.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File build/prepare-assets.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File build/package.ps1
```

Run these commands from the repository root.

The package script runs Rust tests, builds the release and creates `dist/Sheet2MIDI-portable-win64.zip`. Run the integration smoke test with

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File build/smoke.ps1
```

The smoke test checks low-resolution PNG and multi-page PDF conversion with a BPM override and transposition. It requires the portable directory produced by the package build.

Run `node --test test/i18n.test.js` to validate all language tables.
The [release draft workflow](.github/workflows/prepare-release-draft.yml)
builds the native executable and assembles a draft using the engines from the
0.3.0 multilingual release. It never publishes the draft automatically.

## Repository layout

| Path | Purpose |
| --- | --- |
| `src-tauri/` | Rust pipeline, MIDI exporter and native shell |
| `desktop-ui/` | Embedded desktop interface |
| `build/` | Asset preparation, packaging and smoke tests |
| `test/` | Synthetic test fixture generators |
| `docs/` | Project illustrations |

Generated builds, engine copies, local settings and user scores are excluded from Git. Third-party components retain their own licenses. See [THIRD_PARTY.md](THIRD_PARTY.md) before distributing a bundle.

## Licenses & source provenance

The wrapper invokes unmodified external tools. [Audiveris 5.11.0](https://github.com/Audiveris/audiveris/releases/tag/5.11.0) is licensed under AGPLv3 and [MuseScore 4.7.8](https://github.com/musescore/MuseScore/releases/tag/v4.7.8) under GPLv3. The bundle also includes [OpenJDK/Zulu](https://github.com/openjdk/jdk25u), [Poppler](https://gitlab.freedesktop.org/poppler/poppler) and Microsoft’s proprietary [WebView2 Runtime](https://developer.microsoft.com/en-us/microsoft-edge/webview2/).

The [notices and license texts](THIRD_PARTY_NOTICES/README.md) list component versions and sources. See [Source access and redistribution](THIRD_PARTY_NOTICES/SOURCE_ACCESS.md) for source links, distribution requirements and outstanding provenance checks. [LICENSE](LICENSE) applies to the original wrapper code.
