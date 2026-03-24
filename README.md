# YouClip

Most video tools optimize for watching. YouClip optimizes for retaining knowledge.

![screenshot](./screenshot.png)

If you regularly save talks, interviews, lectures, or long-form videos and want them to become searchable, translatable, summarizable study material on your own machine, that is the problem this project is built to solve.

YouClip is a local-first macOS app for building a personal library of YouTube videos. It imports video metadata and subtitles with `yt-dlp`, stores everything on your machine, and lets you read transcripts, generate translations, create summaries and notes, and continue watching where you left off.

Built with Tauri, React, TypeScript, Rust, and Codex, the app is designed for people who treat video content as study material rather than disposable feed content.


## What YouClip Does

YouClip turns a YouTube URL into a structured local record that can include:

- video metadata
- subtitle or auto-subtitle transcripts
- synchronized timed transcript segments
- AI-generated translations
- AI-generated summaries
- timestamped reading notes
- playback progress and library state
- bring your own key llm

## Core Features

### Import and library management

- Import videos from YouTube URLs
- Fetch metadata and transcripts in the background with bundled `yt-dlp`
- Keep a local library with `new`, `done`, and `trash` states
- Restore trashed items without losing transcript or reading data

### Transcript-first reading experience

- Read cleaned transcripts with paragraph grouping
- Sync transcript navigation with video timestamps
- Retry transcript fetching when a previous attempt failed
- Support subtitle, auto-subtitle, and manual transcript source shapes in the data model

### Translation workflow

- Configure multiple LLM profiles
- Choose separate profiles for translation and summarization
- Translate transcripts into a target language with chunked requests
- Persist partial translation progress so interrupted jobs can resume
- Track progress and errors for long-running jobs

### Summary workflow

- Generate summaries from the source transcript or a translation
- Store summaries as reusable local records
- Track summary job status independently from transcript and translation status

### Watch and study

- Resume playback from the last saved position
- Jump to moments by clicking timed transcript content
- Add timestamped notes while watching or reading
- Search inside long reading panes

### Local-first and privacy-conscious by default

- SQLite for structured records
- Filesystem storage for transcript, translation, and summary text blobs
- macOS Keychain for API keys
- No hosted backend required

## Typical Workflow

1. Paste a YouTube URL into YouClip.
2. The app creates a local video record and starts fetching metadata and subtitles with `yt-dlp`.
3. Open the saved video to read the transcript and review synchronized segments.
4. Optionally run translation with your selected LLM profile.
5. Generate a summary for quick review.
6. Keep notes, resume playback later, and move finished videos to `Done`.

## Tech Stack

- Frontend: React 18, TypeScript, Vite
- Desktop shell: Tauri 2
- Backend: Rust
- Local storage: SQLite + filesystem
- Video/transcript acquisition: `yt-dlp`
- LLM integration: OpenAI-compatible APIs, Azure OpenAI, and similar endpoints via configurable profiles

## Project Structure

```text
src/                React UI, application state, API bindings
src-tauri/src/      Tauri/Rust backend, storage, import, translation, summary logic
src-tauri/resources Bundled runtime resources such as yt-dlp
```

## Development

### Requirements

- macOS
- Node.js 18+
- Rust toolchain
- Tauri build prerequisites for macOS

### Install dependencies

```bash
npm install
```

### Run the frontend only

```bash
npm run dev
```

### Run the desktop app

```bash
npx tauri dev
```

### Build the frontend bundle

```bash
npm run build
```

### Check the Rust backend

```bash
cargo check --manifest-path src-tauri/Cargo.toml
```

### Run Rust tests

```bash
cargo test --manifest-path src-tauri/Cargo.toml
```

## Verified Commands

The following commands were executed successfully in this repository while preparing this README:

- `npm run build`
- `cargo check --manifest-path src-tauri/Cargo.toml`
- `cargo test --manifest-path src-tauri/Cargo.toml`

## Data Storage

YouClip stores app data under:

```text
~/Library/Application Support/YouClip
```

That directory contains the local SQLite database and per-video files such as transcripts, translations, and summaries.

## Current Status

The repository already includes working implementations for:

- SQLite-backed video, transcript, translation, summary, note, and settings storage
- YouTube metadata and transcript import
- Resumable translation jobs
- Summary generation
- Notes management
- Playback state persistence
- macOS Keychain integration for LLM API keys

Planned improvements still called out in product notes include search/filter polish, export features, and more UI refinement.

