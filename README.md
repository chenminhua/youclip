# YouClip

Local-first macOS app for importing YouTube videos, storing transcripts, and managing translation variants.

## Current status

This repository now includes the initial Tauri + React skeleton:

- three-pane desktop UI shell
- typed frontend API boundary
- Rust Tauri commands for import/list/detail flows
- placeholder in-memory data model shaped for later SQLite and file persistence

## Development

1. `npm install`
2. `npm run dev`
3. `cargo tauri dev`

## Next implementation targets

- replace in-memory Rust state with SQLite + file-backed storage
- integrate `yt-dlp` transcript fetch flow
- add Azure OpenAI streaming translation
