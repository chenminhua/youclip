# YouClip Mac App

YouClip is a local-first Mac App built with Tauri that lets users save YouTube videos, fetch transcripts, translate them using configurable LLMs, and generate summaries. It acts as a personal local library for video content.

## 1. User Workflow

To add a new video, the user clicks "Add" and pastes a YouTube URL. The app automatically fetches the video metadata and transcript using `yt-dlp`.

Translation is optional. The user can choose to auto-translate upon import or trigger it manually later. Translation and summarization are performed using user-configured LLM profiles (e.g., Azure OpenAI, OpenAI, or compatible endpoints).

All data (video metadata, transcripts, translations, summaries) is persisted locally in an SQLite database and the filesystem.

The user can:
- **Watch** the video with a synchronized transcript.
- **Read** the transcript, translation, or summary.
- **Manage** their library by marking videos as "Done" or moving them to "Trash".
- **Configure** multiple LLM profiles for different tasks (Translation vs. Summarization).

## 2. Goals

### Primary goals

- **Local-first & Private:** No external backend service to maintain. All data lives on the user's machine.
- **Native Experience:** Fast, responsive macOS desktop app.
- **Flexible AI:** Bring your own keys/endpoints for LLMs.
- **Resilient:** Offline access to saved transcripts and translations.

## 3. Product Scope

The app is a local saved workspace for YouTube videos.

Each imported video becomes a local record containing:
- Metadata (channel, title, duration, thumbnail)
- Playback state (last position, detailed status)
- Transcripts (raw and cleaned)
- Translations (multiple variants possible)
- Summaries (derived from transcript or translation)

## 4. Core User Stories

### Import & Library
- As a user, I can paste a YouTube URL to import a video.
- As a user, I can see the import progress (metadata fetch, transcript download).
- As a user, I can organize my library by marking videos as "Done" or "Deleted" (Trash).
- As a user, I can restore videos from the Trash.

### Consumption
- As a user, I can watch the video and see the transcript scroll in sync.
- As a user, my playback position is saved automatically, so I can resume later.
- As a user, I can jump to a specific part of the video by clicking a transcript segment.

### AI Features (Translation & Summary)
- As a user, I can configure multiple LLM profiles (API Key, Base URL, Model Name).
- As a user, I can select specific profiles for Translation and Summarization tasks.
- As a user, I can trigger translation for a video into a target language (default `zh-CN`).
- As a user, I can generate a summary of the video content.
- As a user, I can cancel and resume long-running translation tasks.

## 5. Functional Requirements

### FR-1 Import Video
- Validate YouTube URL.
- Extract video ID.
- Create local `VideoRecord`.
- background execution of `yt-dlp` to fetch metadata and transcript.

### FR-2 Transcript Management
- Store raw VTT and cleaned text.
- Parse VTT into `TimedTextSegment` for playback synchronization.
- Handle multiple subtitle sources (manual, auto-generated).

### FR-3 LLM Configuration
- Allow users to create, update, and delete `LlmProfile`s.
- Securely store API keys in macOS Keychain.
- Allow selection of a default "Translation Profile" and "Summary Profile".

### FR-4 Translation
- Split transcript into chunks (approx 2000 chars) to fit context windows.
- Stream requests to the configured LLM endpoint.
- Persist partial progress to allow resumption if interrupted.
- Store results as `TranslationRecord`.

### FR-5 Summarization
- Generate summaries from either the source transcript or a translation.
- Store results as `SummaryRecord`.

### FR-6 Playback & State
- Track `playback_position_seconds` updates during video watch.
- Persist `library_state` (new, done, deleted).

## 6. Non-Functional Requirements

- **Local-first:** SQLite for structured data, filesystem for large text blobs.
- **Security:** API keys stored in Keychain, not plain text.
- **Performance:** UI should not block during long-running background tasks (downloads, LLM streaming).

## 7. Data Model

The application uses SQLite (`app.db`) with the following core entities:

### `VideoRecord`
- `id`, `youtube_url`, `youtube_video_id`
- `title`, `channel_name`, `thumbnail_url`, `duration_seconds`
- `playback_position_seconds`: Last watched position.
- `status`: Overall processing status.
- `library_state`: 'new', 'done', 'deleted'.

### `TranscriptRecord`
- `video_id`
- `source_type`: 'subtitle', 'auto_subtitle'.
- `clean_text_path`, `raw_vtt_path`.
- `timed_segments`: JSON structure for sync.

### `TranslationRecord`
- `video_id`, `transcript_id`
- `target_language`, `model_name`
- `status`: 'pending', 'running', 'completed', 'failed'.
- `progress`: Tracks current chunk/total chunks.

### `SummaryRecord`
- `video_id`, `source_record_id`
- `source_kind`: 'transcript' or 'translation'.
- `text`: The generated summary.

### `LlmProfile` & `AppSettings`
- `llm_profiles`: configuration for different providers.
- `app_settings`: pointers to active profiles.

## 8. Architecture

### Frontend (React + TypeScript + Vite)
- **Stores:** State management for the library and active video.
- **API Layer:** `src/api.ts` wraps Tauri commands.
- **UI:** Components for Video List, Player, Transcript View, Markdown rendering (for summaries).

### Backend (Rust / Tauri)
- **`lib.rs`:** Core business logic.
- **Database:** `rusqlite` for SQLite interactions.
- **Command Execution:** `std::process::Command` for `yt-dlp`.
- **HTTP Client:** `reqwest` for calling LLM APIs.
- **Security:** Keytar/Security framework integration for Keychain access.

## 9. Implementation Status

### Completed
- [x] Basic Tauri + React setup.
- [x] SQLite database schema and migration system.
- [x] `yt-dlp` integration for metadata and transcripts.
- [x] Video Library UI (List, Detail).
- [x] Video Player with Transcript Sync.
- [x] Configurable LLM Profiles with Keychain storage.
- [x] Translation pipeline (chunking, streaming, persistence).
- [x] Summarization pipeline.
- [x] Library management (Done/Trash states).

### In Progress / Next
- [ ] Search and Filter functionality for the library.
- [ ] Export features (Markdown, PDF).
- [ ] UI Polish (Better loading states, error handling).
- [ ] Support for more video platforms (optional).
