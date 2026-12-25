# Sheet2MIDI 0.2.0

A portable Windows studio for converting sheet music images and PDFs to MIDI locally.

## Features

* Native Tauri 2 interface with drag-and-drop and a queue
* Automatic image scaling and Audiveris retries
* BPM override, transposition and PDF page selection
* Rust MIDI export with a MuseScore fallback
* Optional MusicXML, MXL, WAV, MP3 and OGG exports
* OMR diagnostics and logs

## Getting started

Extract the entire ZIP to a writable folder and run `Sheet2MIDI.exe`. The portable package includes the required runtimes.

## Notes

Recognition depends on scan quality. Check the results and tempo markings. The wrapper is MIT licensed. Third-party components retain their respective licenses. Versions, license texts and sources are listed in `licenses/` and [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES/README.md).

## Test coverage

Rust unit tests and local PNG, PDF, BPM and MuseScore export smoke tests passed. Testing on a second Windows machine remains outstanding.
