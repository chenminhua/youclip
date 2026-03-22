# YouClip Mac App

YouClip is a Mac App built by Tauri, it can let user save youtube videos they like, and save the transcript, translate to specific language and summarize it.

## 1. User Workflow

To add a new video, user click Add and paste a youtube URL, app will fetch transcript locally with `yt-dlp` and translate the transcript with LLM (starting with Azure OpenAI). The video and transcript and translate result will persist locally by default. If the transcript language is the same as the target translate language, we can skip the translate process. User can also click summarize to summarize the original language or the translated language, both will be persisted locally after completed.

User can even input a note for a video.

User can see a list of all the saved videos and go back to any of them to review.

## 2. Layout

Refer to ./layout.png


## 2. Goals

### Primary goals

- No server to maintain
- Native-feeling macOS desktop app
- Every pasted video is automatically processed (get transcript, translate)
- Historical videos clip can be reopened and reviewed later

## 3. Product Scope

The app is a local saved workspace for YouTube videos.

Each imported video becomes a local record. A record can contain:

- video metadata like channel, title, url
- transcript
- translation
- optional summarizations for transcript and translation
- timestamps and logs for troubleshooting

The app should feel closer to a local library than a one-off translator tool.

## 4. Core User Stories

### Import

- As a user, I can paste a YouTube URL into the app.
- As a user, the app automatically creates a local record as soon as I submit the URL, with transcript and translation.
- As a user, I can see whether transcript fetching succeeded or failed.
- We default the translation target language to chinese for now.

### Read and translate

- As a user, I can view the transcript for the selected video.
- As a user, I can choose a model such as `gpt-5-mini` or `gpt-5.1`.
- As a user, I can start translation and watch the result stream into the UI.

### History

- As a user, I can browse previously imported videos.
- As a user, I can reopen a previous record and inspect transcript and translation.
- As a user, I can retry transcript fetching or translation for failed items.
- As a user, I can retranslate the same video with another model or another target language.

### Persistence

- As a user, I do not lose imported videos when I close the app.
- As a user, transcript and translation remain available offline after they have been saved locally.

### Configuration

- As a user, I can configure translate language (For now, I can choose chinese, japanese, korea)
- As a user, I can configure models, (URL, model, key)

## 6. Functional Requirements

### FR-1 Import a video

When a user submits a YouTube URL:

- validate URL format
- extract video id if possible
- create local record immediately
- set initial status to `pending`
- begin metadata/transcript fetch and translate

### FR-2 Automatic local persistence

The app must persist each imported video locally by default.

Persistence should happen:

- immediately on record creation
- after transcript fetch
- during translation progress
- after translation completes

### FR-3 Transcript fetch

The app fetches transcript using local `yt-dlp`.

Requirements:

- support normal subtitles and auto subtitles
- support configurable subtitle language preference
- support cookie-based access if needed
- store raw source subtitle file when available
- store cleaned transcript text

### FR-4 Translation

The app sends transcript text to Azure OpenAI.

Requirements:

- support `gpt-5-mini`
- support `gpt-5.1`
- stream output into the UI
- split long transcript into chunks
- save partial and final output locally

### FR-5 Translation variants

A single video can have multiple translation outputs.

Variant identity should include:

- target language
- model
- prompt profile or translation mode
- creation timestamp

### FR-6 History browsing

Users can browse all imported videos.

Requirements:

- sort by most recent
- search by title, channel, URL
- filter by status
- reopen any historical item

### FR-7 Retry and resume

Requirements:

- retry transcript fetch
- retry translation
- restart translation with a different model
- keep prior outputs unless user explicitly deletes them

## 7. Non-Functional Requirements

### Local-first

- No external backend
- Local data should remain readable and recoverable

### Reliability

- Failed transcript fetch should not destroy record state
- App should survive interruption during streaming translation

### Performance

- Library list should remain responsive with hundreds of records
- Translation streaming should not block the UI thread

### Security

- Azure API keys must not be stored in plain text inside app files
- Sensitive credentials should use macOS Keychain

### Maintainability

- Core logic should be testable outside the UI layer
- External tool integration should be isolated behind small service modules

## 8. Data Model

Recommended first version: SQLite for structured indexing plus files for large text blobs.

Reasoning:

- better querying than JSON files alone
- easier search/filter/history support
- still local and simple
- transcript and translation files remain inspectable on disk

### 8.1 Record entities

#### VideoRecord

- `id`: local UUID
- `youtube_url`
- `youtube_video_id`
- `title`
- `channel_name`
- `thumbnail_url`
- `duration_seconds`
- `status`
- `created_at`
- `updated_at`
- `last_opened_at`
- `notes` optional

#### TranscriptRecord

- `id`
- `video_id`
- `source_type` (`subtitle`, `auto_subtitle`, `manual_import`)
- `source_language`
- `raw_vtt_path`
- `clean_text_path`
- `fetch_status`
- `fetch_error`
- `created_at`
- `updated_at`

#### TranslationRecord

- `id`
- `video_id`
- `transcript_id`
- `target_language`
- `model_name`
- `prompt_profile`
- `status`
- `output_text_path`
- `partial_output_text_path`
- `error_message`
- `created_at`
- `updated_at`

### 8.2 Suggested local file layout

```text
~/Library/Application Support/YTTranslator/
  app.db
  videos/
    <video_id or local_uuid>/
      metadata.json
      transcript/
        raw.vtt
        clean.txt
      translations/
        zh-CN__gpt-5-mini__2026-03-22T10-00-00.txt
        zh-CN__gpt-5.1__2026-03-22T10-05-00.txt
        partial__zh-CN__gpt-5.1__current.txt
```

`metadata.json` is optional if SQLite already stores metadata, but keeping it can make manual inspection easier.

## 9. Architecture

## 9.1 Why Tauri

Tauri fits this project because:

- no dedicated backend is required
- desktop shell is lightweight compared with Electron
- Rust backend is good for process execution and filesystem work
- frontend can be built quickly with a modern web stack

## 9.2 High-level architecture

### Frontend

Recommended stack:

- React
- TypeScript
- Vite
- a simple component system, or light UI library if needed

Responsibilities:

- render three-pane app
- manage local UI state
- show streaming transcript/translation updates
- handle search, filters, selection, settings

### Tauri/Rust backend

Responsibilities:

- call `yt-dlp`
- parse transcript files or orchestrate parser invocation
- call Azure OpenAI
- handle streaming from Azure OpenAI
- persist metadata to SQLite
- read/write transcript and translation files
- integrate with macOS Keychain or bridge to secure storage plugin

### External dependencies

- `yt-dlp`
- Azure OpenAI REST API

## 10. Suggested Module Design

### Frontend modules

- `library-store`
- `video-detail-view`
- `transcript-view`
- `translation-view`
- `settings-view`
- `import-form`

### Backend modules

- `youtube_service`
- `transcript_parser`
- `translation_service`
- `storage_service`
- `settings_service`
- `credential_service`

## 11. Tauri Technical Plan

## 11.1 Frontend recommendation

Use:

- React + TypeScript
- Zustand or TanStack Query sized state management, not a heavy global architecture
- plain CSS modules or Tailwind if you want fast iteration

For this app, simple local state plus a small store is enough.

## 11.2 Backend recommendation

Use Rust commands for discrete actions:

- `import_video(url)`
- `fetch_transcript(video_id)`
- `start_translation(video_id, transcript_id, model, target_language)`
- `list_videos()`
- `get_video_detail(video_id)`
- `list_translation_variants(video_id)`
- `open_local_storage_path()`

Use Tauri events for progress:

- transcript fetch progress
- translation chunk streamed
- status updates
- failure notifications

## 11.3 Streaming translation

Recommended approach:

- Rust backend sends request to Azure OpenAI
- backend parses server-sent event stream
- backend emits partial text chunks to frontend via Tauri event channel
- frontend appends chunks to translation panel in real time
- backend writes partial output to disk as checkpoints

This avoids exposing raw network stream parsing complexity to the frontend.

## 11.4 `yt-dlp` integration

Preferred approach:

- detect local `yt-dlp`
- if not found, show setup instructions
- run `yt-dlp` as a subprocess from Rust
- write subtitle files into app-managed temp directory
- parse `.vtt` to clean transcript text

Optional later:

- bundle a managed `yt-dlp` path
- add update helper UI

## 11.5 Credential management

Recommended:

- store Azure OpenAI API key in macOS Keychain
- store non-sensitive settings in app config file

Settings to store:

- Azure base URL
- default model
- default target language
- preferred subtitle language
- `yt-dlp` path if customized

Do not store:

- API key in plain text JSON or `.env`

## 11.6 Database choice

Recommended:

- SQLite via `rusqlite` or `sqlx`

Reason:

- local app
- easy backup
- structured queries
- simple migration path

## 12. Detailed Flows

### 12.1 Import flow

1. User pastes URL and submits.
2. Frontend calls `import_video(url)`.
3. Backend creates `VideoRecord` with `pending` status.
4. Backend tries to fetch basic metadata and transcript.
5. Backend stores transcript artifacts locally.
6. Backend emits completion or failure state.
7. Frontend updates library and opens the new record.

### 12.2 Translation flow

1. User selects model and target language.
2. User clicks translate.
3. Frontend calls `start_translation(...)`.
4. Backend creates `TranslationRecord` with `running` status.
5. Backend chunks transcript.
6. Backend streams each chunk to Azure OpenAI.
7. Backend emits partial text to frontend.
8. Backend appends partial output to file.
9. Backend marks translation as `completed` or `failed`.

### 12.3 Reopen history flow

1. User clicks a record in library.
2. Frontend loads video details, transcript, and translation variants.
3. Middle and right panes render saved data instantly from local storage.

## 13. Error Handling

Common failure categories:

- invalid YouTube URL
- `yt-dlp` missing
- `yt-dlp` transcript fetch blocked
- no subtitles available
- Azure key missing
- Azure OpenAI request failure
- streaming interrupted

Requirements:

- preserve record even on failure
- store human-readable error message
- show retry action
- never delete previous successful translation when a retry fails

## 14. Settings

Suggested settings page:

- Azure OpenAI base URL
- Azure API key status
- default model
- default target language
- preferred subtitle language
- `yt-dlp` path
- local library path

Optional:

- transcript cleanup rules
- translation prompt style

## 15. V1 Decision Summary

For the first usable version, I recommend:

- Tauri + React + TypeScript
- Rust backend for subprocess, storage, and streaming
- SQLite for index data
- transcript and translation stored as text files
- Keychain for Azure key
- left pane for history, middle for transcript, right for translation
- auto-save every pasted video immediately
- support `gpt-5-mini` and `gpt-5.1`

## 16. MVP Scope

### Must-have

- import YouTube URL
- auto-create local record
- fetch transcript
- show transcript
- translate with `gpt-5-mini` and `gpt-5.1`
- stream translation
- save all data locally
- browse history
- reopen old records

### Nice-to-have but not required for MVP

- editable transcript
- export markdown
- dual-language aligned view
- summary mode
- thumbnail caching
- prompt presets

## 17. Implementation Phases

### Phase 1: foundation

- initialize Tauri app
- create three-pane skeleton UI
- create SQLite schema
- implement local record creation
- implement library list

### Phase 2: transcript pipeline

- integrate `yt-dlp`
- support subtitle fetch and parsing
- persist transcript files
- show transcript in middle pane

### Phase 3: translation pipeline

- integrate Azure OpenAI
- implement chunking
- implement stream events
- persist translation outputs
- support variant list

### Phase 4: polish

- settings UI
- retry flows
- search and filters
- better error states
- export actions

## 18. Open Questions

These are worth deciding before implementation:

- Should transcript be editable in V1 or read-only?
- Should a new import automatically start translation or wait for explicit user action?
- Should one video support multiple target languages in V1?
- Do you want summary as a separate artifact in V1 or later?
- Should the app store thumbnails locally?

## 19. Recommendation

Proceed with a local-first Tauri macOS app with this product shape:

- the app is a persistent YouTube translation library
- every pasted URL becomes a saved record
- transcript and translations are local assets
- translation runs directly from the app to Azure OpenAI

This keeps operations simple while still leaving room for a clean product that can grow beyond a personal script.
