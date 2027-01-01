# Sheet2MIDI 2.0.0 — Featherweight

A complete rewrite. Sheet2MIDI is now a single native executable: no bundled
browser, no bundled Java, no bundled recognition engine.

## Size

| | v1.0.0 | v2.0.0 |
| --- | ---: | ---: |
| Download | 728 MB | about 2 MB |
| Installed | about 1.5 GB unpacked | 4.4 MB, one file |

The recognition engine (Audiveris, 85 MB) is downloaded once, on request, only
if you actually recognize sheet music. MusicXML and MIDI conversions need
nothing else.

## Speed

- MusicXML, MXL and MIDI conversions are native and finish in milliseconds
  (about 14 ms for a typical score, previously several seconds through an
  external converter).
- Sheet recognition runs every page in **one** Audiveris session instead of
  one session per page, so the Java startup cost is paid once per document.
  Pages that fail are retried together at a higher resolution, up to three
  attempts total.
- WAV audio is rendered by a built-in synthesizer; no external program is
  started.

## What is new

- Native desktop interface (egui): drag and drop, a conversion queue with live
  progress, five themes, and the same 18 languages as before.
- Native MusicXML to MIDI converter: chords, multiple parts and voices, ties,
  repeats and endings, dynamics, articulations, grace notes, transposition,
  percussion and tempo markings including dotted beat units.
- Exports: MIDI (always), WAV (built in), MusicXML, MXL, and optionally MP3
  and OGG through your own MuseScore installation.
- Command line mode in the same executable, including JSON output for scripts.
- One-click Audiveris install with checksum verification and a cancel button.
- Everything runs locally. No account, no network calls after installation,
  no telemetry.

## Honest limits

- Recognition quality and speed are bounded by Audiveris. A clean 300 DPI scan
  of one page takes a few seconds; poor scans take longer or fail.
- The 18 interface languages are fully translated for the labels shared with
  v1. Labels added in 2.0 are translated into German and shown in English
  otherwise.
- MP3 and OGG need MuseScore installed separately. WAV does not.
