# Sheet2MIDI 0.2.0

Portables Windows-Studio für die lokale Umwandlung von Notenbildern und PDFs in MIDI.

## Funktionen

* Native Tauri-2-Oberfläche mit Drag-and-drop und Warteschlange
* Automatische Bildskalierung und Audiveris-Wiederholungsversuche
* BPM-Override, Transposition und PDF-Seitenwahl
* MIDI-Export in Rust mit MuseScore-Fallback
* Optionale MusicXML-, MXL-, WAV-, MP3- und OGG-Ausgabe
* OMR-Diagnose und Protokolle

## Start

Das ZIP vollständig in einen beschreibbaren Ordner entpacken und `Sheet2MIDI.exe` starten. Die portable Ausgabe enthält die benötigten Laufzeiten.

## Hinweise

Die Erkennung hängt von der Scanqualität ab. Ergebnisse und Tempoangaben prüfen. Der eigene Wrapper steht unter MIT. Drittkomponenten behalten ihre jeweiligen Lizenzen. Versionen, Lizenztexte und Quellen stehen im Ordner `licenses/` und unter [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES/README.md).

## Prüfumfang

Rust-Unit-Tests sowie lokale PNG-, PDF-, BPM- und MuseScore-Export-Smoke-Tests waren erfolgreich. Ein Test auf einem zweiten Windows-Rechner steht aus.
