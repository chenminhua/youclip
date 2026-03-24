use std::{
    collections::HashMap,
    env,
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use chrono::{SecondsFormat, Utc};
use reqwest::blocking::Client;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{webview::WebviewWindowBuilder, AppHandle, Emitter, Manager, State, WebviewUrl};
use url::Url;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
struct VideoRecord {
    id: String,
    youtube_url: String,
    youtube_video_id: Option<String>,
    title: String,
    channel_name: String,
    thumbnail_url: Option<String>,
    duration_seconds: Option<u32>,
    playback_position_seconds: u32,
    status: String,
    created_at: String,
    updated_at: String,
    last_opened_at: Option<String>,
    library_state: String,
    deleted_at: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
struct ProgressState {
    current: u32,
    total: u32,
    label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
struct TranscriptRecord {
    id: String,
    video_id: String,
    source_type: String,
    source_language: String,
    raw_vtt_path: Option<String>,
    clean_text_path: Option<String>,
    fetch_status: String,
    fetch_error: Option<String>,
    progress: Option<ProgressState>,
    word_count: Option<u32>,
    duration_ms: Option<u64>,
    text: String,
    timed_segments: Vec<TimedTextSegment>,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
struct TranslationRecord {
    id: String,
    video_id: String,
    transcript_id: String,
    target_language: String,
    model_name: String,
    prompt_profile: String,
    status: String,
    output_text_path: Option<String>,
    partial_output_text_path: Option<String>,
    error_message: Option<String>,
    progress: Option<ProgressState>,
    next_chunk_index: u32,
    word_count: Option<u32>,
    duration_ms: Option<u64>,
    text: String,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
struct SummaryRecord {
    id: String,
    video_id: String,
    source_kind: String,
    source_record_id: String,
    source_language: String,
    status: String,
    output_text_path: Option<String>,
    error_message: Option<String>,
    text: String,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
struct NoteRecord {
    id: String,
    video_id: String,
    timestamp_seconds: u32,
    content: String,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
struct VideoDetail {
    video: VideoRecord,
    transcript: Option<TranscriptRecord>,
    translations: Vec<TranslationRecord>,
    summaries: Vec<SummaryRecord>,
    notes: Vec<NoteRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
struct TimedTextSegment {
    start_seconds: u32,
    end_seconds: u32,
    text: String,
}

const DEFAULT_TARGET_LANGUAGE: &str = "zh-CN";
const LOCALHOST_PLUGIN_PORT: u16 = 43123;
const TRANSCRIPT_PROGRESS_TOTAL_STEPS: u32 = 4;
const TRANSLATION_CHUNK_LIMIT: usize = 2_000;
const TRANSLATION_REQUEST_TIMEOUT_SECS: u64 = 120;
const TRANSLATION_MAX_ATTEMPTS: usize = 2;
const TRANSLATION_STALE_AFTER_SECS: i64 = 5 * 60;

#[derive(Debug, Deserialize)]
struct YtDlpMetadata {
    id: Option<String>,
    title: Option<String>,
    channel: Option<String>,
    uploader: Option<String>,
    thumbnail: Option<String>,
    duration: Option<f64>,
    subtitles: Option<HashMap<String, Value>>,
    automatic_captions: Option<HashMap<String, Value>>,
}

struct TranslationConfig {
    base_url: String,
    api_key: String,
    model: String,
    target_language: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
struct LlmProfile {
    id: String,
    name: String,
    base_url: String,
    api_key: String,
    model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
struct AppSettingsPayload {
    llm_profiles: Vec<LlmProfile>,
    translation_profile_id: Option<String>,
    summary_profile_id: Option<String>,
}

#[derive(Debug, Clone)]
struct StoredLlmProfile {
    id: String,
    name: String,
    base_url: String,
    model: String,
}

#[derive(Debug, Clone)]
struct StoredAppSettings {
    llm_profiles: Vec<StoredLlmProfile>,
    translation_profile_id: Option<String>,
    summary_profile_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
struct TranslationProgressEvent {
    video_id: String,
    translation: TranslationRecord,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
struct TranscriptProgressEvent {
    video_id: String,
    transcript: TranscriptRecord,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
struct VideoProgressEvent {
    video: VideoRecord,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
struct SummaryProgressEvent {
    video_id: String,
    summary: SummaryRecord,
}

impl YtDlpMetadata {
    fn title_or_fallback(&self, fallback_video_id: &str) -> String {
        self.title
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| format!("YouTube video {}", fallback_video_id))
    }

    fn channel_or_fallback(&self) -> String {
        self.channel
            .clone()
            .or_else(|| self.uploader.clone())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "Unknown channel".to_string())
    }

    fn duration_seconds(&self) -> Option<u32> {
        self.duration.and_then(|value| {
            if value.is_finite() && value >= 0.0 {
                Some(value.round() as u32)
            } else {
                None
            }
        })
    }
}

#[derive(Clone)]
struct Storage {
    root_dir: PathBuf,
    db_path: PathBuf,
}

impl Storage {
    fn open() -> Result<Self, String> {
        let root_dir = app_storage_root()?;
        fs::create_dir_all(root_dir.join("videos"))
            .map_err(|error| format!("Failed to create app storage directory: {error}"))?;

        let storage = Self {
            db_path: root_dir.join("app.db"),
            root_dir,
        };
        storage.init_schema()?;
        Ok(storage)
    }

    fn connection(&self) -> Result<Connection, String> {
        Connection::open(&self.db_path)
            .map_err(|error| format!("Failed to open SQLite database: {error}"))
    }

    fn init_schema(&self) -> Result<(), String> {
        let connection = self.connection()?;
        connection
            .execute_batch(
                "
                PRAGMA foreign_keys = ON;

                CREATE TABLE IF NOT EXISTS videos (
                  id TEXT PRIMARY KEY,
                  youtube_url TEXT NOT NULL,
                  youtube_video_id TEXT,
                  title TEXT NOT NULL,
                  channel_name TEXT NOT NULL,
                  thumbnail_url TEXT,
                  duration_seconds INTEGER,
                  playback_position_seconds INTEGER NOT NULL DEFAULT 0,
                  status TEXT NOT NULL,
                  created_at TEXT NOT NULL,
                  updated_at TEXT NOT NULL,
                  last_opened_at TEXT,
                  library_state TEXT NOT NULL DEFAULT 'new',
                  deleted_at TEXT,
                  notes TEXT
                );

                CREATE TABLE IF NOT EXISTS transcripts (
                  id TEXT PRIMARY KEY,
                  video_id TEXT NOT NULL UNIQUE,
                  source_type TEXT NOT NULL,
                  source_language TEXT NOT NULL,
                  raw_vtt_path TEXT,
                  clean_text_path TEXT,
                  fetch_status TEXT NOT NULL,
                  fetch_error TEXT,
                  progress_current INTEGER,
                  progress_total INTEGER,
                  progress_label TEXT,
                  word_count INTEGER,
                  duration_ms INTEGER,
                  created_at TEXT NOT NULL,
                  updated_at TEXT NOT NULL,
                  FOREIGN KEY(video_id) REFERENCES videos(id) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS translations (
                  id TEXT PRIMARY KEY,
                  video_id TEXT NOT NULL,
                  transcript_id TEXT NOT NULL,
                  target_language TEXT NOT NULL,
                  model_name TEXT NOT NULL,
                  prompt_profile TEXT NOT NULL,
                  status TEXT NOT NULL,
                  output_text_path TEXT,
                  partial_output_text_path TEXT,
                  error_message TEXT,
                  progress_current INTEGER,
                  progress_total INTEGER,
                  progress_label TEXT,
                  next_chunk_index INTEGER NOT NULL DEFAULT 0,
                  word_count INTEGER,
                  duration_ms INTEGER,
                  created_at TEXT NOT NULL,
                  updated_at TEXT NOT NULL,
                  FOREIGN KEY(video_id) REFERENCES videos(id) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS summaries (
                  id TEXT PRIMARY KEY,
                  video_id TEXT NOT NULL,
                  source_kind TEXT NOT NULL,
                  source_record_id TEXT NOT NULL,
                  source_language TEXT NOT NULL,
                  status TEXT NOT NULL,
                  output_text_path TEXT,
                  error_message TEXT,
                  created_at TEXT NOT NULL,
                  updated_at TEXT NOT NULL,
                  FOREIGN KEY(video_id) REFERENCES videos(id) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS notes (
                  id TEXT PRIMARY KEY,
                  video_id TEXT NOT NULL,
                  timestamp_seconds INTEGER NOT NULL,
                  content TEXT NOT NULL,
                  created_at TEXT NOT NULL,
                  updated_at TEXT NOT NULL,
                  FOREIGN KEY(video_id) REFERENCES videos(id) ON DELETE CASCADE
                );

                CREATE TABLE IF NOT EXISTS llm_profiles (
                  id TEXT PRIMARY KEY,
                  name TEXT NOT NULL UNIQUE,
                  base_url TEXT NOT NULL,
                  model TEXT NOT NULL,
                  created_at TEXT NOT NULL,
                  updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS app_settings (
                  singleton_key INTEGER PRIMARY KEY CHECK (singleton_key = 1),
                  translation_profile_id TEXT,
                  summary_profile_id TEXT,
                  updated_at TEXT NOT NULL,
                  FOREIGN KEY(translation_profile_id) REFERENCES llm_profiles(id) ON DELETE SET NULL,
                  FOREIGN KEY(summary_profile_id) REFERENCES llm_profiles(id) ON DELETE SET NULL
                );

                CREATE INDEX IF NOT EXISTS idx_videos_updated_at ON videos(updated_at DESC);
                CREATE INDEX IF NOT EXISTS idx_translations_video_id ON translations(video_id, created_at DESC);
                CREATE INDEX IF NOT EXISTS idx_summaries_video_id ON summaries(video_id, created_at DESC);
                CREATE INDEX IF NOT EXISTS idx_notes_video_id_timestamp ON notes(video_id, timestamp_seconds ASC, created_at ASC);
                ",
            )
            .map_err(|error| format!("Failed to initialize SQLite schema: {error}"))?;

        let video_columns = {
            let mut statement = connection
                .prepare("PRAGMA table_info(videos)")
                .map_err(|error| format!("Failed to inspect videos schema: {error}"))?;
            let rows = statement
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|error| format!("Failed to read videos schema: {error}"))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|error| format!("Failed to decode videos schema: {error}"))?
        };

        let has_playback_position_column = video_columns
            .iter()
            .any(|name| name == "playback_position_seconds");
        let has_library_state_column = video_columns.iter().any(|name| name == "library_state");
        let has_deleted_at_column = video_columns.iter().any(|name| name == "deleted_at");

        if !has_playback_position_column {
            connection
                .execute(
                    "ALTER TABLE videos ADD COLUMN playback_position_seconds INTEGER NOT NULL DEFAULT 0",
                    [],
                )
                .map_err(|error| format!("Failed to migrate videos schema: {error}"))?;
        }

        if !has_deleted_at_column {
            connection
                .execute("ALTER TABLE videos ADD COLUMN deleted_at TEXT", [])
                .map_err(|error| format!("Failed to migrate videos schema: {error}"))?;
        }

        if !has_library_state_column {
            connection
                .execute(
                    "ALTER TABLE videos ADD COLUMN library_state TEXT NOT NULL DEFAULT 'new'",
                    [],
                )
                .map_err(|error| format!("Failed to migrate videos schema: {error}"))?;
        }

        connection
            .execute(
                "
                UPDATE videos
                SET library_state = CASE
                  WHEN deleted_at IS NOT NULL THEN 'deleted'
                  WHEN library_state IS NULL OR library_state = '' THEN 'new'
                  ELSE library_state
                END
                ",
                [],
            )
            .map_err(|error| format!("Failed to backfill video library state: {error}"))?;

        connection
            .execute(
                "
                CREATE TABLE IF NOT EXISTS summaries (
                  id TEXT PRIMARY KEY,
                  video_id TEXT NOT NULL,
                  source_kind TEXT NOT NULL,
                  source_record_id TEXT NOT NULL,
                  source_language TEXT NOT NULL,
                  status TEXT NOT NULL,
                  output_text_path TEXT,
                  error_message TEXT,
                  created_at TEXT NOT NULL,
                  updated_at TEXT NOT NULL,
                  FOREIGN KEY(video_id) REFERENCES videos(id) ON DELETE CASCADE
                )
                ",
                [],
            )
            .map_err(|error| format!("Failed to migrate summaries schema: {error}"))?;

        connection
            .execute(
                "CREATE INDEX IF NOT EXISTS idx_summaries_video_id ON summaries(video_id, created_at DESC)",
                [],
            )
            .map_err(|error| format!("Failed to add summaries index: {error}"))?;

        connection
            .execute(
                "
                CREATE TABLE IF NOT EXISTS notes (
                  id TEXT PRIMARY KEY,
                  video_id TEXT NOT NULL,
                  timestamp_seconds INTEGER NOT NULL,
                  content TEXT NOT NULL,
                  created_at TEXT NOT NULL,
                  updated_at TEXT NOT NULL,
                  FOREIGN KEY(video_id) REFERENCES videos(id) ON DELETE CASCADE
                )
                ",
                [],
            )
            .map_err(|error| format!("Failed to migrate notes schema: {error}"))?;

        connection
            .execute(
                "CREATE INDEX IF NOT EXISTS idx_notes_video_id_timestamp ON notes(video_id, timestamp_seconds ASC, created_at ASC)",
                [],
            )
            .map_err(|error| format!("Failed to add notes index: {error}"))?;

        let transcript_columns = {
            let mut statement = connection
                .prepare("PRAGMA table_info(transcripts)")
                .map_err(|error| format!("Failed to inspect transcripts schema: {error}"))?;
            let rows = statement
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|error| format!("Failed to read transcripts schema: {error}"))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|error| format!("Failed to decode transcripts schema: {error}"))?
        };

        for (column_name, alter_sql) in [
            (
                "progress_current",
                "ALTER TABLE transcripts ADD COLUMN progress_current INTEGER",
            ),
            (
                "progress_total",
                "ALTER TABLE transcripts ADD COLUMN progress_total INTEGER",
            ),
            (
                "progress_label",
                "ALTER TABLE transcripts ADD COLUMN progress_label TEXT",
            ),
            (
                "word_count",
                "ALTER TABLE transcripts ADD COLUMN word_count INTEGER",
            ),
            (
                "duration_ms",
                "ALTER TABLE transcripts ADD COLUMN duration_ms INTEGER",
            ),
        ] {
            if !transcript_columns.iter().any(|name| name == column_name) {
                connection
                    .execute(alter_sql, [])
                    .map_err(|error| format!("Failed to migrate transcripts schema: {error}"))?;
            }
        }

        let translation_columns = {
            let mut statement = connection
                .prepare("PRAGMA table_info(translations)")
                .map_err(|error| format!("Failed to inspect translations schema: {error}"))?;
            let rows = statement
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|error| format!("Failed to read translations schema: {error}"))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|error| format!("Failed to decode translations schema: {error}"))?
        };

        for (column_name, alter_sql) in [
            (
                "progress_current",
                "ALTER TABLE translations ADD COLUMN progress_current INTEGER",
            ),
            (
                "progress_total",
                "ALTER TABLE translations ADD COLUMN progress_total INTEGER",
            ),
            (
                "progress_label",
                "ALTER TABLE translations ADD COLUMN progress_label TEXT",
            ),
            (
                "next_chunk_index",
                "ALTER TABLE translations ADD COLUMN next_chunk_index INTEGER NOT NULL DEFAULT 0",
            ),
            (
                "word_count",
                "ALTER TABLE translations ADD COLUMN word_count INTEGER",
            ),
            (
                "duration_ms",
                "ALTER TABLE translations ADD COLUMN duration_ms INTEGER",
            ),
        ] {
            if !translation_columns.iter().any(|name| name == column_name) {
                connection
                    .execute(alter_sql, [])
                    .map_err(|error| format!("Failed to migrate translations schema: {error}"))?;
            }
        }

        connection
            .execute(
                "
                INSERT INTO app_settings (singleton_key, translation_profile_id, summary_profile_id, updated_at)
                VALUES (1, NULL, NULL, ?1)
                ON CONFLICT(singleton_key) DO NOTHING
                ",
                [timestamp_now()],
            )
            .map_err(|error| format!("Failed to initialize settings row: {error}"))?;

        Ok(())
    }

    fn get_app_settings(&self) -> Result<StoredAppSettings, String> {
        let connection = self.connection()?;
        let mut statement = connection
            .prepare(
                "
                SELECT id, name, base_url, model
                FROM llm_profiles
                ORDER BY datetime(updated_at) DESC, datetime(created_at) DESC
                ",
            )
            .map_err(|error| format!("Failed to prepare llm profile query: {error}"))?;

        let profile_rows = statement
            .query_map([], |row| {
                Ok(StoredLlmProfile {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    base_url: row.get(2)?,
                    model: row.get(3)?,
                })
            })
            .map_err(|error| format!("Failed to query llm profiles: {error}"))?;

        let llm_profiles = profile_rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("Failed to decode llm profiles: {error}"))?;

        let (translation_profile_id, summary_profile_id) = connection
            .query_row(
                "
                SELECT translation_profile_id, summary_profile_id
                FROM app_settings
                WHERE singleton_key = 1
                ",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|error| format!("Failed to load app settings: {error}"))?;

        Ok(StoredAppSettings {
            llm_profiles,
            translation_profile_id,
            summary_profile_id,
        })
    }

    fn replace_app_settings(&self, settings: &StoredAppSettings) -> Result<(), String> {
        let mut connection = self.connection()?;
        let transaction = connection
            .transaction()
            .map_err(|error| format!("Failed to start settings transaction: {error}"))?;

        transaction
            .execute("DELETE FROM llm_profiles", [])
            .map_err(|error| format!("Failed to replace llm profiles: {error}"))?;

        let now = timestamp_now();
        for profile in &settings.llm_profiles {
            transaction
                .execute(
                    "
                    INSERT INTO llm_profiles (id, name, base_url, model, created_at, updated_at)
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                    ",
                    params![
                        profile.id,
                        profile.name,
                        profile.base_url,
                        profile.model,
                        &now,
                        &now
                    ],
                )
                .map_err(|error| format!("Failed to persist llm profile: {error}"))?;
        }

        transaction
            .execute(
                "
                INSERT INTO app_settings (singleton_key, translation_profile_id, summary_profile_id, updated_at)
                VALUES (1, ?1, ?2, ?3)
                ON CONFLICT(singleton_key) DO UPDATE SET
                  translation_profile_id = excluded.translation_profile_id,
                  summary_profile_id = excluded.summary_profile_id,
                  updated_at = excluded.updated_at
                ",
                params![
                    settings.translation_profile_id,
                    settings.summary_profile_id,
                    &now
                ],
            )
            .map_err(|error| format!("Failed to persist app settings: {error}"))?;

        transaction
            .commit()
            .map_err(|error| format!("Failed to commit settings transaction: {error}"))
    }

    fn list_videos(&self) -> Result<Vec<VideoRecord>, String> {
        let connection = self.connection()?;
        let mut statement = connection
            .prepare(
                "
                SELECT
                  id, youtube_url, youtube_video_id, title, channel_name, thumbnail_url,
                  duration_seconds, playback_position_seconds, status, created_at, updated_at, last_opened_at, library_state, deleted_at, notes
                FROM videos
                ORDER BY datetime(updated_at) DESC, datetime(created_at) DESC
                ",
            )
            .map_err(|error| format!("Failed to prepare list_videos query: {error}"))?;

        let rows = statement
            .query_map([], map_video_row)
            .map_err(|error| format!("Failed to query videos: {error}"))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("Failed to decode videos: {error}"))
    }

    fn get_video_detail(&self, video_id: &str) -> Result<VideoDetail, String> {
        let connection = self.connection()?;
        let video = connection
            .query_row(
                "
                SELECT
                  id, youtube_url, youtube_video_id, title, channel_name, thumbnail_url,
                  duration_seconds, playback_position_seconds, status, created_at, updated_at, last_opened_at, library_state, deleted_at, notes
                FROM videos
                WHERE id = ?1
                ",
                [video_id],
                map_video_row,
            )
            .optional()
            .map_err(|error| format!("Failed to load video detail: {error}"))?
            .ok_or_else(|| "Video not found".to_string())?;

        let transcript = connection
            .query_row(
                "
                SELECT
                  id, video_id, source_type, source_language, raw_vtt_path, clean_text_path,
                  fetch_status, fetch_error, progress_current, progress_total, progress_label,
                  word_count, duration_ms, created_at, updated_at
                FROM transcripts
                WHERE video_id = ?1
                ",
                [video_id],
                map_transcript_row,
            )
            .optional()
            .map_err(|error| format!("Failed to load transcript detail: {error}"))?
            .map(hydrate_transcript);

        let mut statement = connection
            .prepare(
                "
                SELECT
                  id, video_id, transcript_id, target_language, model_name, prompt_profile,
                  status, output_text_path, partial_output_text_path, error_message,
                  progress_current, progress_total, progress_label, next_chunk_index,
                  word_count, duration_ms, created_at, updated_at
                FROM translations
                WHERE video_id = ?1
                ORDER BY datetime(created_at) DESC
                ",
            )
            .map_err(|error| format!("Failed to prepare translations query: {error}"))?;

        let translation_rows = statement
            .query_map([video_id], map_translation_row)
            .map_err(|error| format!("Failed to query translations: {error}"))?;
        let translations = translation_rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("Failed to decode translations: {error}"))?
            .into_iter()
            .map(hydrate_translation)
            .collect();

        let mut summary_statement = connection
            .prepare(
                "
                SELECT
                  id, video_id, source_kind, source_record_id, source_language,
                  status, output_text_path, error_message, created_at, updated_at
                FROM summaries
                WHERE video_id = ?1
                ORDER BY CASE source_kind WHEN 'transcript' THEN 0 ELSE 1 END, datetime(created_at) DESC
                ",
            )
            .map_err(|error| format!("Failed to prepare summaries query: {error}"))?;

        let summary_rows = summary_statement
            .query_map([video_id], map_summary_row)
            .map_err(|error| format!("Failed to query summaries: {error}"))?;
        let summaries = summary_rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("Failed to decode summaries: {error}"))?
            .into_iter()
            .map(hydrate_summary)
            .collect();

        let mut note_statement = connection
            .prepare(
                "
                SELECT
                  id, video_id, timestamp_seconds, content, created_at, updated_at
                FROM notes
                WHERE video_id = ?1
                ORDER BY timestamp_seconds ASC, datetime(created_at) ASC
                ",
            )
            .map_err(|error| format!("Failed to prepare notes query: {error}"))?;

        let note_rows = note_statement
            .query_map([video_id], map_note_row)
            .map_err(|error| format!("Failed to query notes: {error}"))?;
        let notes = note_rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("Failed to decode notes: {error}"))?;

        Ok(VideoDetail {
            video,
            transcript,
            translations,
            summaries,
            notes,
        })
    }

    fn find_video_by_youtube_video_id(
        &self,
        youtube_video_id: &str,
    ) -> Result<Option<VideoRecord>, String> {
        let connection = self.connection()?;
        connection
            .query_row(
                "
                SELECT
                  id, youtube_url, youtube_video_id, title, channel_name, thumbnail_url,
                  duration_seconds, playback_position_seconds, status, created_at, updated_at, last_opened_at, library_state, deleted_at, notes
                FROM videos
                WHERE youtube_video_id = ?1
                LIMIT 1
                ",
                [youtube_video_id],
                map_video_row,
            )
            .optional()
            .map_err(|error| format!("Failed to check duplicate video: {error}"))
    }

    fn upsert_video(&self, video: &VideoRecord) -> Result<(), String> {
        let connection = self.connection()?;
        connection
            .execute(
                "
                INSERT INTO videos (
                  id, youtube_url, youtube_video_id, title, channel_name, thumbnail_url,
                  duration_seconds, playback_position_seconds, status, created_at, updated_at, last_opened_at, library_state, deleted_at, notes
                )
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                ON CONFLICT(id) DO UPDATE SET
                  youtube_url = excluded.youtube_url,
                  youtube_video_id = excluded.youtube_video_id,
                  title = excluded.title,
                  channel_name = excluded.channel_name,
                  thumbnail_url = excluded.thumbnail_url,
                  duration_seconds = excluded.duration_seconds,
                  playback_position_seconds = excluded.playback_position_seconds,
                  status = excluded.status,
                  updated_at = excluded.updated_at,
                  last_opened_at = excluded.last_opened_at,
                  library_state = excluded.library_state,
                  deleted_at = excluded.deleted_at,
                  notes = excluded.notes
                ",
                params![
                    video.id,
                    video.youtube_url,
                    video.youtube_video_id,
                    video.title,
                    video.channel_name,
                    video.thumbnail_url,
                    video.duration_seconds.map(i64::from),
                    i64::from(video.playback_position_seconds),
                    video.status,
                    video.created_at,
                    video.updated_at,
                    video.last_opened_at,
                    video.library_state,
                    video.deleted_at,
                    video.notes
                ],
            )
            .map_err(|error| format!("Failed to persist video record: {error}"))?;
        Ok(())
    }

    fn upsert_transcript(&self, transcript: &TranscriptRecord) -> Result<(), String> {
        let connection = self.connection()?;
        connection
            .execute(
                "
                INSERT INTO transcripts (
                  id, video_id, source_type, source_language, raw_vtt_path, clean_text_path,
                  fetch_status, fetch_error, progress_current, progress_total, progress_label,
                  word_count, duration_ms, created_at, updated_at
                )
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                ON CONFLICT(video_id) DO UPDATE SET
                  id = excluded.id,
                  source_type = excluded.source_type,
                  source_language = excluded.source_language,
                  raw_vtt_path = excluded.raw_vtt_path,
                  clean_text_path = excluded.clean_text_path,
                  fetch_status = excluded.fetch_status,
                  fetch_error = excluded.fetch_error,
                  progress_current = excluded.progress_current,
                  progress_total = excluded.progress_total,
                  progress_label = excluded.progress_label,
                  word_count = excluded.word_count,
                  duration_ms = excluded.duration_ms,
                  updated_at = excluded.updated_at
                ",
                params![
                    transcript.id,
                    transcript.video_id,
                    transcript.source_type,
                    transcript.source_language,
                    transcript.raw_vtt_path,
                    transcript.clean_text_path,
                    transcript.fetch_status,
                    transcript.fetch_error,
                    transcript.progress.as_ref().map(|value| value.current),
                    transcript.progress.as_ref().map(|value| value.total),
                    transcript.progress.as_ref().map(|value| value.label.clone()),
                    transcript.word_count.map(i64::from),
                    transcript.duration_ms.map(|value| value as i64),
                    transcript.created_at,
                    transcript.updated_at
                ],
            )
            .map_err(|error| format!("Failed to persist transcript record: {error}"))?;
        Ok(())
    }

    fn upsert_translation(&self, translation: &TranslationRecord) -> Result<(), String> {
        let connection = self.connection()?;
        connection
            .execute(
                "
                INSERT INTO translations (
                  id, video_id, transcript_id, target_language, model_name, prompt_profile,
                  status, output_text_path, partial_output_text_path, error_message,
                  progress_current, progress_total, progress_label, next_chunk_index,
                  word_count, duration_ms, created_at, updated_at
                )
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
                ON CONFLICT(id) DO UPDATE SET
                  transcript_id = excluded.transcript_id,
                  target_language = excluded.target_language,
                  model_name = excluded.model_name,
                  prompt_profile = excluded.prompt_profile,
                  status = excluded.status,
                  output_text_path = excluded.output_text_path,
                  partial_output_text_path = excluded.partial_output_text_path,
                  error_message = excluded.error_message,
                  progress_current = excluded.progress_current,
                  progress_total = excluded.progress_total,
                  progress_label = excluded.progress_label,
                  next_chunk_index = excluded.next_chunk_index,
                  word_count = excluded.word_count,
                  duration_ms = excluded.duration_ms,
                  updated_at = excluded.updated_at
                ",
                params![
                    translation.id,
                    translation.video_id,
                    translation.transcript_id,
                    translation.target_language,
                    translation.model_name,
                    translation.prompt_profile,
                    translation.status,
                    translation.output_text_path,
                    translation.partial_output_text_path,
                    translation.error_message,
                    translation.progress.as_ref().map(|value| value.current),
                    translation.progress.as_ref().map(|value| value.total),
                    translation.progress.as_ref().map(|value| value.label.clone()),
                    i64::from(translation.next_chunk_index),
                    translation.word_count.map(i64::from),
                    translation.duration_ms.map(|value| value as i64),
                    translation.created_at,
                    translation.updated_at
                ],
            )
            .map_err(|error| format!("Failed to persist translation record: {error}"))?;
        Ok(())
    }

    fn delete_translations_for_video(&self, video_id: &str) -> Result<(), String> {
        let connection = self.connection()?;
        connection
            .execute("DELETE FROM translations WHERE video_id = ?1", [video_id])
            .map_err(|error| format!("Failed to remove translation records: {error}"))?;
        Ok(())
    }

    fn list_incomplete_translations(&self) -> Result<Vec<TranslationRecord>, String> {
        let connection = self.connection()?;
        let mut statement = connection
            .prepare(
                "
                SELECT
                  id, video_id, transcript_id, target_language, model_name, prompt_profile,
                  status, output_text_path, partial_output_text_path, error_message,
                  progress_current, progress_total, progress_label, next_chunk_index,
                  word_count, duration_ms, created_at, updated_at
                FROM translations
                WHERE status IN ('pending', 'running')
                ORDER BY datetime(updated_at) DESC
                ",
            )
            .map_err(|error| format!("Failed to prepare incomplete translations query: {error}"))?;

        let rows = statement
            .query_map([], map_translation_row)
            .map_err(|error| format!("Failed to query incomplete translations: {error}"))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("Failed to decode incomplete translations: {error}"))
    }

    fn list_incomplete_transcripts(&self) -> Result<Vec<TranscriptRecord>, String> {
        let connection = self.connection()?;
        let mut statement = connection
            .prepare(
                "
                SELECT
                  id, video_id, source_type, source_language, raw_vtt_path, clean_text_path,
                  fetch_status, fetch_error, progress_current, progress_total, progress_label,
                  word_count, duration_ms, created_at, updated_at
                FROM transcripts
                WHERE fetch_status IN ('pending', 'running')
                ORDER BY datetime(updated_at) DESC
                ",
            )
            .map_err(|error| format!("Failed to prepare incomplete transcripts query: {error}"))?;

        let rows = statement
            .query_map([], map_transcript_row)
            .map_err(|error| format!("Failed to query incomplete transcripts: {error}"))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("Failed to decode incomplete transcripts: {error}"))
    }

    fn upsert_summary(&self, summary: &SummaryRecord) -> Result<(), String> {
        let connection = self.connection()?;
        connection
            .execute(
                "
                INSERT INTO summaries (
                  id, video_id, source_kind, source_record_id, source_language,
                  status, output_text_path, error_message, created_at, updated_at
                )
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                ON CONFLICT(id) DO UPDATE SET
                  source_kind = excluded.source_kind,
                  source_record_id = excluded.source_record_id,
                  source_language = excluded.source_language,
                  status = excluded.status,
                  output_text_path = excluded.output_text_path,
                  error_message = excluded.error_message,
                  updated_at = excluded.updated_at
                ",
                params![
                    summary.id,
                    summary.video_id,
                    summary.source_kind,
                    summary.source_record_id,
                    summary.source_language,
                    summary.status,
                    summary.output_text_path,
                    summary.error_message,
                    summary.created_at,
                    summary.updated_at
                ],
            )
            .map_err(|error| format!("Failed to persist summary record: {error}"))?;
        Ok(())
    }

    fn delete_summaries_for_video(&self, video_id: &str) -> Result<(), String> {
        let connection = self.connection()?;
        connection
            .execute("DELETE FROM summaries WHERE video_id = ?1", [video_id])
            .map_err(|error| format!("Failed to remove summary records: {error}"))?;
        Ok(())
    }

    fn update_video_playback_position(
        &self,
        video_id: &str,
        playback_position_seconds: u32,
    ) -> Result<VideoRecord, String> {
        let connection = self.connection()?;
        connection
            .execute(
                "
                UPDATE videos
                SET playback_position_seconds = ?2
                WHERE id = ?1
                ",
                params![video_id, i64::from(playback_position_seconds)],
            )
            .map_err(|error| format!("Failed to update playback position: {error}"))?;

        connection
            .query_row(
                "
                SELECT
                  id, youtube_url, youtube_video_id, title, channel_name, thumbnail_url,
                  duration_seconds, playback_position_seconds, status, created_at, updated_at, last_opened_at, library_state, deleted_at, notes
                FROM videos
                WHERE id = ?1
                ",
                [video_id],
                map_video_row,
            )
            .optional()
            .map_err(|error| format!("Failed to reload video after playback update: {error}"))?
            .ok_or_else(|| "Video not found".to_string())
    }

    fn update_video_library_state(
        &self,
        video_id: &str,
        library_state: &str,
        deleted_at: Option<&str>,
    ) -> Result<VideoRecord, String> {
        let connection = self.connection()?;
        let updated_at = timestamp_now();
        connection
            .execute(
                "
                UPDATE videos
                SET library_state = ?2, deleted_at = ?3, updated_at = ?4
                WHERE id = ?1
                ",
                params![video_id, library_state, deleted_at, updated_at],
            )
            .map_err(|error| format!("Failed to update library state: {error}"))?;

        connection
            .query_row(
                "
                SELECT
                  id, youtube_url, youtube_video_id, title, channel_name, thumbnail_url,
                  duration_seconds, playback_position_seconds, status, created_at, updated_at, last_opened_at, library_state, deleted_at, notes
                FROM videos
                WHERE id = ?1
                ",
                [video_id],
                map_video_row,
            )
            .optional()
            .map_err(|error| format!("Failed to reload video after library state update: {error}"))?
            .ok_or_else(|| "Video not found".to_string())
    }

    fn create_note(
        &self,
        video_id: &str,
        timestamp_seconds: u32,
        content: &str,
    ) -> Result<NoteRecord, String> {
        let connection = self.connection()?;
        let normalized_content = content.trim();
        if normalized_content.is_empty() {
            return Err("Note content is required.".to_string());
        }

        connection
            .query_row("SELECT id FROM videos WHERE id = ?1", [video_id], |row| {
                row.get::<_, String>(0)
            })
            .optional()
            .map_err(|error| format!("Failed to validate note target video: {error}"))?
            .ok_or_else(|| "Video not found".to_string())?;

        let now = timestamp_now();
        let note = NoteRecord {
            id: format!("note-{}", Uuid::new_v4()),
            video_id: video_id.to_string(),
            timestamp_seconds,
            content: normalized_content.to_string(),
            created_at: now.clone(),
            updated_at: now,
        };

        connection
            .execute(
                "
                INSERT INTO notes (id, video_id, timestamp_seconds, content, created_at, updated_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                ",
                params![
                    note.id,
                    note.video_id,
                    i64::from(note.timestamp_seconds),
                    note.content,
                    note.created_at,
                    note.updated_at
                ],
            )
            .map_err(|error| format!("Failed to persist note: {error}"))?;

        Ok(note)
    }

    fn delete_note(&self, note_id: &str) -> Result<(), String> {
        let connection = self.connection()?;
        let deleted_rows = connection
            .execute("DELETE FROM notes WHERE id = ?1", [note_id])
            .map_err(|error| format!("Failed to delete note: {error}"))?;

        if deleted_rows == 0 {
            return Err("Note not found".to_string());
        }

        Ok(())
    }

    fn video_dir(&self, video_id: &str) -> PathBuf {
        self.root_dir.join("videos").join(video_id)
    }

    fn transcript_dir(&self, video_id: &str) -> PathBuf {
        self.video_dir(video_id).join("transcript")
    }

    fn translations_dir(&self, video_id: &str) -> PathBuf {
        self.video_dir(video_id).join("translations")
    }

    fn summaries_dir(&self, video_id: &str) -> PathBuf {
        self.video_dir(video_id).join("summaries")
    }
}

struct AppState {
    storage: Arc<Storage>,
}

fn app_storage_root() -> Result<PathBuf, String> {
    let home = env::var("HOME").map_err(|_| "HOME environment variable is not set.".to_string())?;
    Ok(PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("YouClip"))
}

fn timestamp_now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn translation_is_stale(updated_at: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(updated_at)
        .map(|timestamp| (Utc::now() - timestamp.with_timezone(&Utc)).num_seconds() >= TRANSLATION_STALE_AFTER_SECS)
        .unwrap_or(false)
}

fn keychain_service_name(profile_id: &str) -> String {
    format!("YouClip.llm.{profile_id}")
}

fn load_api_key_from_keychain(profile_id: &str) -> Result<String, String> {
    let output = Command::new("security")
        .args([
            "find-generic-password",
            "-s",
            &keychain_service_name(profile_id),
            "-a",
            profile_id,
            "-w",
        ])
        .output()
        .map_err(|error| format!("Failed to read macOS Keychain: {error}"))?;

    if !output.status.success() {
        let detail = yt_dlp_error_detail(&output.stdout, &output.stderr, output.status);
        return Err(format!("Missing API key in macOS Keychain for profile {profile_id}: {detail}"));
    }

    let api_key = String::from_utf8(output.stdout)
        .map_err(|error| format!("Keychain returned non-UTF-8 API key: {error}"))?;
    Ok(api_key.trim_end_matches(['\r', '\n']).to_string())
}

fn save_api_key_to_keychain(profile_id: &str, api_key: &str) -> Result<(), String> {
    let output = Command::new("security")
        .args([
            "add-generic-password",
            "-U",
            "-s",
            &keychain_service_name(profile_id),
            "-a",
            profile_id,
            "-w",
            api_key,
        ])
        .output()
        .map_err(|error| format!("Failed to write macOS Keychain: {error}"))?;

    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "Failed to write macOS Keychain: {}",
            yt_dlp_error_detail(&output.stdout, &output.stderr, output.status)
        ))
    }
}

fn delete_api_key_from_keychain(profile_id: &str) {
    let _ = Command::new("security")
        .args([
            "delete-generic-password",
            "-s",
            &keychain_service_name(profile_id),
            "-a",
            profile_id,
        ])
        .output();
}

fn hydrate_app_settings(settings: StoredAppSettings) -> Result<AppSettingsPayload, String> {
    let llm_profiles = settings
        .llm_profiles
        .into_iter()
        .map(|profile| {
            Ok(LlmProfile {
                api_key: load_api_key_from_keychain(&profile.id)?,
                id: profile.id,
                name: profile.name,
                base_url: profile.base_url,
                model: profile.model,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    Ok(AppSettingsPayload {
        llm_profiles,
        translation_profile_id: settings.translation_profile_id,
        summary_profile_id: settings.summary_profile_id,
    })
}

fn validate_app_settings(settings: &AppSettingsPayload) -> Result<(), String> {
    let mut seen_names = std::collections::HashSet::new();
    let profile_ids: std::collections::HashSet<_> =
        settings.llm_profiles.iter().map(|profile| profile.id.as_str()).collect();

    for profile in &settings.llm_profiles {
        let profile_id = profile.id.trim();
        let name = profile.name.trim();
        let base_url = profile.base_url.trim();
        let api_key = profile.api_key.trim();
        let model = profile.model.trim();

        if profile_id.is_empty() {
            return Err("Each LLM profile must have an id.".to_string());
        }
        if name.is_empty() {
            return Err("Each LLM profile must have a name.".to_string());
        }
        if !seen_names.insert(name.to_ascii_lowercase()) {
            return Err(format!("LLM name \"{name}\" already exists."));
        }
        if base_url.is_empty() {
            return Err(format!("LLM \"{name}\" must include a URL."));
        }
        if Url::parse(base_url).is_err() {
            return Err(format!("LLM \"{name}\" has an invalid URL."));
        }
        if api_key.is_empty() {
            return Err(format!("LLM \"{name}\" must include an API key."));
        }
        if model.is_empty() {
            return Err(format!("LLM \"{name}\" must include a model."));
        }
    }

    for (selected_id, usage) in [
        (&settings.translation_profile_id, "translation"),
        (&settings.summary_profile_id, "summarize"),
    ] {
        if let Some(profile_id) = selected_id {
            if !profile_ids.contains(profile_id.as_str()) {
                return Err(format!("Selected {usage} LLM no longer exists."));
            }
        }
    }

    Ok(())
}

fn save_app_settings_payload(
    storage: &Storage,
    settings: AppSettingsPayload,
) -> Result<AppSettingsPayload, String> {
    validate_app_settings(&settings)?;

    let existing = storage.get_app_settings()?;
    let existing_ids: std::collections::HashSet<_> = existing
        .llm_profiles
        .iter()
        .map(|profile| profile.id.clone())
        .collect();
    let next_ids: std::collections::HashSet<_> = settings
        .llm_profiles
        .iter()
        .map(|profile| profile.id.clone())
        .collect();

    for profile in &settings.llm_profiles {
        save_api_key_to_keychain(&profile.id, profile.api_key.trim())?;
    }

    for removed_id in existing_ids.difference(&next_ids) {
        delete_api_key_from_keychain(removed_id);
    }

    let stored = StoredAppSettings {
        llm_profiles: settings
            .llm_profiles
            .iter()
            .map(|profile| StoredLlmProfile {
                id: profile.id.clone(),
                name: profile.name.trim().to_string(),
                base_url: profile.base_url.trim().to_string(),
                model: profile.model.trim().to_string(),
            })
            .collect(),
        translation_profile_id: settings.translation_profile_id.clone(),
        summary_profile_id: settings.summary_profile_id.clone(),
    };

    storage.replace_app_settings(&stored)?;
    hydrate_app_settings(storage.get_app_settings()?)
}

fn load_translation_config(storage: &Storage, usage: &str) -> Result<TranslationConfig, String> {
    let settings = storage.get_app_settings()?;
    let selected_profile_id = match usage {
        "translation" => settings.translation_profile_id,
        "summary" => settings.summary_profile_id,
        _ => None,
    }
    .ok_or_else(|| format!("No {usage} LLM has been selected in configuration."))?;

    let profile = settings
        .llm_profiles
        .into_iter()
        .find(|profile| profile.id == selected_profile_id)
        .ok_or_else(|| format!("Selected {usage} LLM was not found."))?;

    Ok(TranslationConfig {
        base_url: profile.base_url,
        api_key: load_api_key_from_keychain(&profile.id)?,
        model: profile.model,
        target_language: DEFAULT_TARGET_LANGUAGE.to_string(),
    })
}

fn extract_youtube_video_id(raw_url: &str) -> Option<String> {
    let url = Url::parse(raw_url).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();

    if matches!(
        host.as_str(),
        "www.youtube.com" | "youtube.com" | "m.youtube.com"
    ) {
        if url.path() == "/watch" {
            return url
                .query_pairs()
                .find(|(key, _)| key == "v")
                .map(|(_, value)| value.into_owned())
                .filter(|value| !value.is_empty());
        }

        if let Some(id) = url.path().strip_prefix("/shorts/") {
            return Some(id.split('/').next().unwrap_or_default().to_string())
                .filter(|value| !value.is_empty());
        }
    }

    if host == "youtu.be" {
        return url
            .path()
            .trim_start_matches('/')
            .split('/')
            .next()
            .map(str::to_string)
            .filter(|value| !value.is_empty());
    }

    None
}

fn split_text_for_translation(text: &str, max_chars: usize) -> Vec<String> {
    let normalized = text.trim();
    if normalized.is_empty() {
        return Vec::new();
    }

    let mut chunks = Vec::new();
    let mut current = String::new();

    for paragraph in normalized.split("\n\n") {
        let candidate = paragraph.trim();
        if candidate.is_empty() {
            continue;
        }

        if candidate.len() > max_chars {
            if !current.is_empty() {
                chunks.push(current.trim().to_string());
                current.clear();
            }

            let mut start = 0;
            while start < candidate.len() {
                let mut end = (start + max_chars).min(candidate.len());
                while !candidate.is_char_boundary(end) {
                    end -= 1;
                }
                chunks.push(candidate[start..end].trim().to_string());
                start = end;
            }
            continue;
        }

        let separator = if current.is_empty() { 0 } else { 2 };
        if current.len() + separator + candidate.len() > max_chars {
            chunks.push(current.trim().to_string());
            current.clear();
        }

        if !current.is_empty() {
            current.push_str("\n\n");
        }
        current.push_str(candidate);
    }

    if !current.trim().is_empty() {
        chunks.push(current.trim().to_string());
    }

    chunks
}

fn run_yt_dlp(args: &[String]) -> Result<Vec<u8>, String> {
    let output = Command::new(resolve_yt_dlp_path()?)
        .args(args)
        .output()
        .map_err(|error| format!("Failed to launch yt-dlp: {error}"))?;

    if output.status.success() {
        return Ok(output.stdout);
    }

    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let detail = if !stderr.is_empty() {
        stderr
    } else if !stdout.is_empty() {
        stdout
    } else {
        format!("yt-dlp exited with status {}", output.status)
    };

    Err(detail)
}

fn resolve_yt_dlp_path() -> Result<PathBuf, String> {
    let mut candidates = Vec::new();

    let bundled_dev_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("yt-dlp");
    candidates.push(bundled_dev_path);

    if let Ok(current_exe) = env::current_exe() {
        if let Some(contents_dir) = current_exe.parent().and_then(Path::parent) {
            candidates.push(contents_dir.join("Resources").join("yt-dlp"));
            candidates.push(contents_dir.join("Resources").join("resources").join("yt-dlp"));
        }
    }

    if let Some(explicit_path) = env::var_os("YT_DLP_PATH") {
        candidates.push(PathBuf::from(explicit_path));
    }

    for candidate in &candidates {
        if candidate.is_file() {
            return Ok(candidate.clone());
        }
    }

    let checked = candidates
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");

    Err(format!(
        "Unable to locate bundled yt-dlp. Checked: {checked}"
    ))
}

fn yt_dlp_error_detail(stdout: &[u8], stderr: &[u8], status: std::process::ExitStatus) -> String {
    let stderr_text = String::from_utf8_lossy(stderr).trim().to_string();
    let stdout_text = String::from_utf8_lossy(stdout).trim().to_string();

    if !stderr_text.is_empty() {
        stderr_text
    } else if !stdout_text.is_empty() {
        stdout_text
    } else {
        format!("yt-dlp exited with status {status}")
    }
}

fn build_translation_prompt(target_language: &str, text: &str) -> String {
    format!(
        "Translate the following YouTube transcript into {}. Keep the meaning accurate, keep paragraph breaks where natural, and do not add commentary or explanations. If the source is already in the target language, lightly clean it up instead.\n\nTranscript:\n{}",
        target_language, text
    )
}

fn build_summary_prompt(source_label: &str, source_language: &str, text: &str) -> String {
    format!(
        "Summarize the following YouTube {source_label} in {source_language}. Keep the summary concise but information-dense. Use short paragraphs, preserve the main arguments, key examples, and notable conclusions. Do not mention that this is a summary and do not add facts that are not in the text.\n\nContent:\n{text}"
    )
}

fn extract_translation_text(payload: &Value) -> Option<String> {
    if let Some(output_text) = payload.get("output_text").and_then(Value::as_str) {
        let normalized = output_text.trim();
        if !normalized.is_empty() {
            return Some(normalized.to_string());
        }
    }

    let mut parts = Vec::new();
    for item in payload
        .get("output")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for content in item
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if content.get("type").and_then(Value::as_str) == Some("output_text") {
                if let Some(text) = content.get("text").and_then(Value::as_str) {
                    let normalized = text.trim();
                    if !normalized.is_empty() {
                        parts.push(normalized.to_string());
                    }
                }
            }
        }
    }

    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

fn translate_chunk(
    client: &Client,
    config: &TranslationConfig,
    chunk: &str,
    chunk_index: usize,
    total_chunks: usize,
) -> Result<String, String> {
    let endpoint = format!("{}/responses", config.base_url.trim_end_matches('/'));
    let prompt = format!(
        "Chunk {chunk_index}/{total_chunks}\n\n{}",
        build_translation_prompt(&config.target_language, chunk),
        chunk_index = chunk_index + 1,
        total_chunks = total_chunks
    );

    let request_body = serde_json::json!({
        "model": config.model,
        "input": prompt
    });

    let mut last_error = None;
    for attempt in 1..=TRANSLATION_MAX_ATTEMPTS {
        let response = client
            .post(&endpoint)
            .header("api-key", &config.api_key)
            .header("content-type", "application/json")
            .json(&request_body)
            .send();

        let response = match response {
            Ok(value) => value,
            Err(error) => {
                let detail = format!(
                    "Azure OpenAI request failed on attempt {attempt}/{max_attempts}: {}",
                    format_error_chain(&error),
                    max_attempts = TRANSLATION_MAX_ATTEMPTS
                );
                last_error = Some(detail);
                if attempt < TRANSLATION_MAX_ATTEMPTS {
                    thread::sleep(Duration::from_millis(750));
                    continue;
                }
                return Err(
                    last_error.unwrap_or_else(|| "Azure OpenAI request failed.".to_string())
                );
            }
        };

        let status = response.status();
        if !status.is_success() {
            let body = response
                .text()
                .unwrap_or_else(|_| "Failed to read Azure error body.".to_string());
            return Err(format!("Azure OpenAI returned {}: {}", status, body));
        }

        let payload = response
            .json::<Value>()
            .map_err(|error| format!("Failed to parse Azure OpenAI response: {error}"))?;

        return extract_translation_text(&payload)
            .ok_or_else(|| "Azure OpenAI response did not include translated text.".to_string());
    }

    Err(last_error.unwrap_or_else(|| "Azure OpenAI request failed.".to_string()))
}

fn summarize_text(
    client: &Client,
    config: &TranslationConfig,
    source_label: &str,
    source_language: &str,
    text: &str,
) -> Result<String, String> {
    let endpoint = format!("{}/responses", config.base_url.trim_end_matches('/'));
    let request_body = serde_json::json!({
        "model": config.model,
        "input": build_summary_prompt(source_label, source_language, text)
    });

    let response = client
        .post(&endpoint)
        .header("api-key", &config.api_key)
        .header("content-type", "application/json")
        .json(&request_body)
        .send()
        .map_err(|error| {
            format!(
                "Azure OpenAI summary request failed: {}",
                format_error_chain(&error)
            )
        })?;

    let status = response.status();
    if !status.is_success() {
        let body = response
            .text()
            .unwrap_or_else(|_| "Failed to read Azure error body.".to_string());
        return Err(format!("Azure OpenAI returned {}: {}", status, body));
    }

    let payload = response
        .json::<Value>()
        .map_err(|error| format!("Failed to parse Azure OpenAI summary response: {error}"))?;

    extract_translation_text(&payload)
        .ok_or_else(|| "Azure OpenAI response did not include summary text.".to_string())
}

fn format_error_chain(error: &dyn Error) -> String {
    let mut parts = vec![error.to_string()];
    let mut current = error.source();

    while let Some(source) = current {
        parts.push(source.to_string());
        current = source.source();
    }

    parts.join(": ")
}

fn fetch_video_metadata(url: &str) -> Result<YtDlpMetadata, String> {
    let args = vec![
        "--dump-single-json".to_string(),
        "--skip-download".to_string(),
        "--no-warnings".to_string(),
        "--no-playlist".to_string(),
        url.to_string(),
    ];

    let stdout = run_yt_dlp(&args)?;
    serde_json::from_slice::<YtDlpMetadata>(&stdout)
        .map_err(|error| format!("Failed to parse yt-dlp metadata: {error}"))
}

fn choose_subtitle_file(files: &[PathBuf]) -> Option<PathBuf> {
    let mut candidates = files.to_vec();
    candidates.sort_by_key(|path| subtitle_priority(path));
    candidates.into_iter().next()
}

fn subtitle_priority(path: &Path) -> u8 {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default();

    if name.contains(".en.") || name.contains(".en-") {
        return 0;
    }

    if name.contains(".zh-Hans.") || name.contains(".zh-Hant.") || name.contains(".zh.") {
        return 1;
    }

    if name.contains(".ja.") || name.contains(".ko.") {
        return 2;
    }

    3
}

fn extract_language_tag(path: &Path, video_id: &str) -> String {
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    let without_ext = file_name.strip_suffix(".vtt").unwrap_or(file_name);
    let prefix = format!("{video_id}.");
    let language = without_ext.strip_prefix(&prefix).unwrap_or(without_ext);

    language.to_string()
}

fn strip_html_tags(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut inside_tag = false;

    for character in text.chars() {
        match character {
            '<' => inside_tag = true,
            '>' => inside_tag = false,
            _ if !inside_tag => output.push(character),
            _ => {}
        }
    }

    output
}

fn decode_html_entities(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

fn parse_vtt_timestamp(raw: &str) -> Option<u32> {
    let parts = raw
        .trim()
        .split([':', '.'])
        .map(str::trim)
        .collect::<Vec<_>>();

    let (hours, minutes, seconds, millis) = match parts.as_slice() {
        [hours, minutes, seconds, millis] => (
            hours.parse::<u32>().ok()?,
            minutes.parse::<u32>().ok()?,
            seconds.parse::<u32>().ok()?,
            millis.parse::<u32>().ok()?,
        ),
        [minutes, seconds, millis] => (
            0,
            minutes.parse::<u32>().ok()?,
            seconds.parse::<u32>().ok()?,
            millis.parse::<u32>().ok()?,
        ),
        _ => return None,
    };

    Some(hours * 3600 + minutes * 60 + seconds + u32::from(millis >= 500))
}

fn normalize_caption_line(raw_line: &str) -> String {
    let plain = decode_html_entities(&strip_html_tags(raw_line.trim()));
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_vtt_timed_segments(content: &str) -> Vec<TimedTextSegment> {
    let mut segments = Vec::new();
    let mut active_start = None;
    let mut active_end = None;
    let mut active_lines = Vec::new();

    let flush_segment = |segments: &mut Vec<TimedTextSegment>,
                         active_start: &mut Option<u32>,
                         active_end: &mut Option<u32>,
                         active_lines: &mut Vec<String>| {
        let Some(start_seconds) = *active_start else {
            active_lines.clear();
            *active_end = None;
            return;
        };

        let text = active_lines.join(" ").trim().to_string();
        let end_seconds = active_end.unwrap_or(start_seconds).max(start_seconds);

        active_lines.clear();
        *active_start = None;
        *active_end = None;

        if text.is_empty() {
            return;
        }

        if segments
            .last()
            .is_some_and(|last| last.text == text && last.start_seconds == start_seconds)
        {
            return;
        }

        segments.push(TimedTextSegment {
            start_seconds,
            end_seconds,
            text,
        });
    };

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();

        if trimmed.is_empty() {
            flush_segment(
                &mut segments,
                &mut active_start,
                &mut active_end,
                &mut active_lines,
            );
            continue;
        }

        if trimmed == "WEBVTT"
            || trimmed.starts_with("Kind:")
            || trimmed.starts_with("Language:")
            || trimmed.starts_with("NOTE")
            || trimmed.starts_with("STYLE")
            || trimmed.starts_with("REGION")
        {
            continue;
        }

        if trimmed.contains("-->") {
            flush_segment(
                &mut segments,
                &mut active_start,
                &mut active_end,
                &mut active_lines,
            );

            let mut parts = trimmed.split("-->");
            active_start = parts.next().and_then(parse_vtt_timestamp);
            active_end = parts
                .next()
                .and_then(|value| value.split_whitespace().next())
                .and_then(parse_vtt_timestamp);
            continue;
        }

        if active_start.is_none() || trimmed.chars().all(|character| character.is_ascii_digit()) {
            continue;
        }

        let normalized = normalize_caption_line(trimmed);
        if normalized.is_empty() {
            continue;
        }

        if active_lines.last().is_some_and(|last| last == &normalized) {
            continue;
        }

        active_lines.push(normalized);
    }

    flush_segment(
        &mut segments,
        &mut active_start,
        &mut active_end,
        &mut active_lines,
    );

    segments
}

fn clean_vtt(content: &str) -> String {
    let mut lines = Vec::new();

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty()
            || trimmed == "WEBVTT"
            || trimmed.starts_with("Kind:")
            || trimmed.starts_with("Language:")
            || trimmed.starts_with("NOTE")
            || trimmed.starts_with("STYLE")
            || trimmed.starts_with("REGION")
            || trimmed.contains("-->")
            || trimmed.chars().all(|character| character.is_ascii_digit())
        {
            continue;
        }

        let normalized = normalize_caption_line(trimmed);

        if normalized.is_empty() {
            continue;
        }

        if lines.last().is_some_and(|last| last == &normalized) {
            continue;
        }

        lines.push(normalized);
    }

    lines.join("\n")
}

fn matching_caption_key<'a>(
    captions: &'a Option<HashMap<String, Value>>,
    language_tag: &str,
) -> Option<&'a str> {
    let map = captions.as_ref()?;
    let normalized = language_tag.trim_end_matches("-orig");

    map.keys()
        .find(|key| key.as_str() == language_tag || key.as_str() == normalized)
        .map(String::as_str)
}

fn fetch_transcript(
    app_handle: &AppHandle,
    storage: &Storage,
    local_video_id: &str,
    youtube_video_id: &str,
    url: &str,
    metadata: &YtDlpMetadata,
    created_at: &str,
    updated_at: &str,
) -> Result<(TranscriptRecord, Option<String>), String> {
    let started_at = Instant::now();
    let transcript_dir = storage.transcript_dir(local_video_id);
    fs::create_dir_all(&transcript_dir)
        .map_err(|error| format!("Failed to prepare transcript directory: {error}"))?;

    let downloading = transcript_placeholder(
        local_video_id,
        created_at,
        updated_at,
        "running",
        None,
        Some(progress_state(
            2,
            TRANSCRIPT_PROGRESS_TOTAL_STEPS,
            "Downloading subtitles",
        )),
    );
    let _ = storage.upsert_transcript(&downloading);
    emit_transcript_progress(app_handle, local_video_id, &downloading);

    let output_template = transcript_dir.join("%(id)s.%(ext)s");
    let args = vec![
        "--skip-download".to_string(),
        "--no-warnings".to_string(),
        "--no-playlist".to_string(),
        "--write-subs".to_string(),
        "--write-auto-subs".to_string(),
        "--sub-format".to_string(),
        "vtt".to_string(),
        "--sub-langs".to_string(),
        "en.*,en,zh-Hans.*,zh-Hans,zh.*,zh,ja.*,ja,ko.*,ko,live_chat".to_string(),
        "--output".to_string(),
        output_template.to_string_lossy().to_string(),
        url.to_string(),
    ];

    let output = Command::new(resolve_yt_dlp_path()?)
        .args(&args)
        .output()
        .map_err(|error| format!("Failed to launch yt-dlp: {error}"))?;

    let subtitle_files = fs::read_dir(&transcript_dir)
        .map_err(|error| format!("Failed to read subtitle directory: {error}"))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("vtt"))
        .collect::<Vec<_>>();

    let selected_file = choose_subtitle_file(&subtitle_files).ok_or_else(|| {
        if output.status.success() {
            "yt-dlp completed, but no VTT subtitle file was produced for this video.".to_string()
        } else {
            yt_dlp_error_detail(&output.stdout, &output.stderr, output.status)
        }
    })?;

    let raw_content = fs::read_to_string(&selected_file)
        .map_err(|error| format!("Failed to read subtitle file: {error}"))?;
    let parsing = transcript_placeholder(
        local_video_id,
        created_at,
        updated_at,
        "running",
        None,
        Some(progress_state(
            3,
            TRANSCRIPT_PROGRESS_TOTAL_STEPS,
            "Parsing transcript",
        )),
    );
    let _ = storage.upsert_transcript(&parsing);
    emit_transcript_progress(app_handle, local_video_id, &parsing);
    let clean_text = clean_vtt(&raw_content);

    if clean_text.trim().is_empty() {
        return Err(
            "Subtitle file was downloaded, but no readable transcript text could be extracted."
                .to_string(),
        );
    }

    let clean_path = transcript_dir.join("clean.txt");
    fs::write(&clean_path, clean_text.as_bytes())
        .map_err(|error| format!("Failed to persist cleaned transcript: {error}"))?;

    let language_tag = extract_language_tag(&selected_file, youtube_video_id);
    let source_type = if matching_caption_key(&metadata.subtitles, &language_tag).is_some() {
        "subtitle"
    } else if matching_caption_key(&metadata.automatic_captions, &language_tag).is_some() {
        "auto_subtitle"
    } else {
        "auto_subtitle"
    };

    let warning = if output.status.success() {
        None
    } else {
        Some(yt_dlp_error_detail(
            &output.stdout,
            &output.stderr,
            output.status,
        ))
    };

    Ok((
        TranscriptRecord {
            id: format!("transcript-{local_video_id}"),
            video_id: local_video_id.to_string(),
            source_type: source_type.to_string(),
            source_language: language_tag,
            raw_vtt_path: Some(selected_file.to_string_lossy().to_string()),
            clean_text_path: Some(clean_path.to_string_lossy().to_string()),
            fetch_status: "completed".to_string(),
            fetch_error: warning.clone(),
            progress: Some(progress_state(
                TRANSCRIPT_PROGRESS_TOTAL_STEPS,
                TRANSCRIPT_PROGRESS_TOTAL_STEPS,
                "Transcript ready",
            )),
            word_count: Some(count_words(&clean_text)),
            duration_ms: Some(started_at.elapsed().as_millis() as u64),
            text: clean_text,
            timed_segments: parse_vtt_timed_segments(&raw_content),
            created_at: created_at.to_string(),
            updated_at: updated_at.to_string(),
        },
        warning,
    ))
}

fn transcript_placeholder(
    video_id: &str,
    created_at: &str,
    updated_at: &str,
    fetch_status: &str,
    fetch_error: Option<String>,
    progress: Option<ProgressState>,
) -> TranscriptRecord {
    TranscriptRecord {
        id: format!("transcript-{video_id}"),
        video_id: video_id.to_string(),
        source_type: "auto_subtitle".to_string(),
        source_language: "unknown".to_string(),
        raw_vtt_path: None,
        clean_text_path: None,
        fetch_status: fetch_status.to_string(),
        fetch_error,
        progress,
        word_count: None,
        duration_ms: None,
        text: String::new(),
        timed_segments: Vec::new(),
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
    }
}

fn failure_transcript(
    video_id: &str,
    created_at: &str,
    updated_at: &str,
    error: String,
) -> TranscriptRecord {
    transcript_placeholder(
        video_id,
        created_at,
        updated_at,
        "failed",
        Some(error),
        Some(progress_state(
            0,
            TRANSCRIPT_PROGRESS_TOTAL_STEPS,
            "Transcript failed",
        )),
    )
}

fn imported_video_record(
    local_id: &str,
    youtube_video_id: String,
    url: &str,
    metadata: Option<&YtDlpMetadata>,
    status: &str,
    notes: Option<String>,
    created_at: &str,
    updated_at: &str,
) -> VideoRecord {
    let fallback_title = metadata
        .map(|value| value.title_or_fallback(&youtube_video_id))
        .unwrap_or_else(|| format!("YouTube video {}", youtube_video_id));
    let channel_name = metadata
        .map(YtDlpMetadata::channel_or_fallback)
        .unwrap_or_else(|| "Unknown channel".to_string());
    let thumbnail_url = metadata.and_then(|value| value.thumbnail.clone());
    let duration_seconds = metadata.and_then(YtDlpMetadata::duration_seconds);

    VideoRecord {
        id: local_id.to_string(),
        youtube_url: url.to_string(),
        youtube_video_id: Some(youtube_video_id),
        title: fallback_title,
        channel_name,
        thumbnail_url,
        duration_seconds,
        playback_position_seconds: 0,
        status: status.to_string(),
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
        last_opened_at: Some(updated_at.to_string()),
        library_state: "new".to_string(),
        deleted_at: None,
        notes,
    }
}

fn failed_translation(
    translation_id: &str,
    video_id: &str,
    transcript_id: &str,
    model_name: &str,
    created_at: &str,
    updated_at: &str,
    partial_output_text_path: Option<String>,
    progress: Option<ProgressState>,
    error: String,
) -> TranslationRecord {
    TranslationRecord {
        id: translation_id.to_string(),
        video_id: video_id.to_string(),
        transcript_id: transcript_id.to_string(),
        target_language: DEFAULT_TARGET_LANGUAGE.to_string(),
        model_name: model_name.to_string(),
        prompt_profile: "default".to_string(),
        status: "failed".to_string(),
        output_text_path: None,
        partial_output_text_path,
        error_message: Some(error),
        progress,
        next_chunk_index: 0,
        word_count: None,
        duration_ms: None,
        text: String::new(),
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
    }
}

fn running_translation(
    translation_id: &str,
    video_id: &str,
    transcript_id: &str,
    model_name: &str,
    partial_output_text_path: Option<String>,
    progress: Option<ProgressState>,
    created_at: &str,
    updated_at: &str,
) -> TranslationRecord {
    TranslationRecord {
        id: translation_id.to_string(),
        video_id: video_id.to_string(),
        transcript_id: transcript_id.to_string(),
        target_language: DEFAULT_TARGET_LANGUAGE.to_string(),
        model_name: model_name.to_string(),
        prompt_profile: "default".to_string(),
        status: "running".to_string(),
        output_text_path: None,
        partial_output_text_path,
        error_message: None,
        progress,
        next_chunk_index: 0,
        word_count: None,
        duration_ms: None,
        text: String::new(),
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
    }
}

fn progress_state(current: u32, total: u32, label: impl Into<String>) -> ProgressState {
    ProgressState {
        current,
        total,
        label: label.into(),
    }
}

fn count_words(text: &str) -> u32 {
    text.split_whitespace().count().min(u32::MAX as usize) as u32
}

fn write_text_file(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            format!("Failed to create directory for {}: {error}", path.display())
        })?;
    }

    fs::write(path, text.as_bytes())
        .map_err(|error| format!("Failed to write {}: {error}", path.display()))
}

fn read_text_file(path: &Option<String>) -> String {
    path.as_deref()
        .and_then(|value| fs::read_to_string(value).ok())
        .unwrap_or_default()
}

fn hydrate_transcript(mut transcript: TranscriptRecord) -> TranscriptRecord {
    transcript.text = if transcript.fetch_status == "completed" {
        read_text_file(&transcript.clean_text_path)
    } else if transcript.fetch_status == "failed" {
        transcript
            .fetch_error
            .as_ref()
            .map(|error| format!("Transcript import failed.\n\n{error}"))
            .unwrap_or_default()
    } else {
        String::new()
    };

    if transcript.progress.is_none() {
        transcript.progress = match transcript.fetch_status.as_str() {
            "pending" => Some(progress_state(0, TRANSCRIPT_PROGRESS_TOTAL_STEPS, "Queued")),
            "running" => Some(progress_state(
                1,
                TRANSCRIPT_PROGRESS_TOTAL_STEPS,
                "Fetching transcript",
            )),
            "completed" => Some(progress_state(
                TRANSCRIPT_PROGRESS_TOTAL_STEPS,
                TRANSCRIPT_PROGRESS_TOTAL_STEPS,
                "Transcript ready",
            )),
            "failed" => Some(progress_state(
                0,
                TRANSCRIPT_PROGRESS_TOTAL_STEPS,
                "Transcript failed",
            )),
            _ => None,
        };
    }

    if transcript.fetch_status == "completed" && transcript.timed_segments.is_empty() {
        transcript.timed_segments = transcript
            .raw_vtt_path
            .as_deref()
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|content| parse_vtt_timed_segments(&content))
            .unwrap_or_default();
    }

    transcript
}

fn hydrate_translation(mut translation: TranslationRecord) -> TranslationRecord {
    let primary_text = read_text_file(&translation.output_text_path);
    let partial_text = read_text_file(&translation.partial_output_text_path);

    translation.text = if !primary_text.is_empty() {
        primary_text
    } else if !partial_text.is_empty() {
        partial_text
    } else if translation.status == "failed" {
        translation
            .error_message
            .as_ref()
            .map(|error| format!("Translation failed.\n\n{error}"))
            .unwrap_or_default()
    } else {
        String::new()
    };

    if translation.progress.is_none() {
        translation.progress = match translation.status.as_str() {
            "pending" => Some(progress_state(0, 1, "Queued")),
            "running" => Some(progress_state(0, 1, "Translating")),
            "completed" => Some(progress_state(1, 1, "Translation ready")),
            "failed" => Some(progress_state(0, 1, "Translation failed")),
            _ => None,
        };
    }

    translation
}

fn hydrate_summary(mut summary: SummaryRecord) -> SummaryRecord {
    let primary_text = read_text_file(&summary.output_text_path);

    summary.text = if !primary_text.is_empty() {
        primary_text
    } else if summary.status == "failed" {
        summary
            .error_message
            .as_ref()
            .map(|error| format!("Summary failed.\n\n{error}"))
            .unwrap_or_default()
    } else {
        String::new()
    };

    summary
}

fn normalize_language_tag(value: &str) -> String {
    value.trim().trim_end_matches("-orig").to_ascii_lowercase()
}

fn sanitize_for_filename(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '-'
            }
        })
        .collect()
}

fn timestamp_for_filename(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect()
}

fn update_video_status(
    app_handle: &AppHandle,
    storage: &Storage,
    video_id: &str,
    status: &str,
    notes: Option<String>,
) -> Result<(), String> {
    let mut video = storage.get_video_detail(video_id)?.video;
    let updated_at = timestamp_now();
    video.status = status.to_string();
    video.updated_at = updated_at.clone();
    video.last_opened_at = Some(updated_at);
    video.notes = notes;
    storage.upsert_video(&video)?;
    emit_video_progress(app_handle, &video);
    Ok(())
}

fn build_translation_paths(
    storage: &Storage,
    video_id: &str,
    model_name: &str,
    created_at: &str,
) -> (PathBuf, PathBuf) {
    let translations_dir = storage.translations_dir(video_id);
    let safe_model = sanitize_for_filename(model_name);
    let safe_target = sanitize_for_filename(DEFAULT_TARGET_LANGUAGE);
    let safe_timestamp = timestamp_for_filename(created_at);

    (
        translations_dir.join(format!(
            "partial__{}__{}__current.txt",
            safe_target, safe_model
        )),
        translations_dir.join(format!(
            "{}__{}__{}.txt",
            safe_target, safe_model, safe_timestamp
        )),
    )
}

fn build_summary_path(
    storage: &Storage,
    video_id: &str,
    source_kind: &str,
    source_language: &str,
    created_at: &str,
) -> PathBuf {
    let summaries_dir = storage.summaries_dir(video_id);
    let safe_kind = sanitize_for_filename(source_kind);
    let safe_language = sanitize_for_filename(source_language);
    let safe_timestamp = timestamp_for_filename(created_at);

    summaries_dir.join(format!(
        "{safe_kind}__{safe_language}__{safe_timestamp}.txt"
    ))
}

fn emit_translation_progress(
    app_handle: &AppHandle,
    video_id: &str,
    translation: &TranslationRecord,
) {
    let _ = app_handle.emit(
        "translation-progress",
        TranslationProgressEvent {
            video_id: video_id.to_string(),
            translation: translation.clone(),
        },
    );
}

fn emit_summary_progress(app_handle: &AppHandle, video_id: &str, summary: &SummaryRecord) {
    let _ = app_handle.emit(
        "summary-progress",
        SummaryProgressEvent {
            video_id: video_id.to_string(),
            summary: summary.clone(),
        },
    );
}

fn emit_transcript_progress(app_handle: &AppHandle, video_id: &str, transcript: &TranscriptRecord) {
    let _ = app_handle.emit(
        "transcript-progress",
        TranscriptProgressEvent {
            video_id: video_id.to_string(),
            transcript: transcript.clone(),
        },
    );
}

fn emit_video_progress(app_handle: &AppHandle, video: &VideoRecord) {
    let _ = app_handle.emit(
        "video-progress",
        VideoProgressEvent {
            video: video.clone(),
        },
    );
}

fn summary_placeholder(
    summary_id: &str,
    video_id: &str,
    source_kind: &str,
    source_record_id: &str,
    source_language: &str,
    created_at: &str,
    updated_at: &str,
) -> SummaryRecord {
    SummaryRecord {
        id: summary_id.to_string(),
        video_id: video_id.to_string(),
        source_kind: source_kind.to_string(),
        source_record_id: source_record_id.to_string(),
        source_language: source_language.to_string(),
        status: "running".to_string(),
        output_text_path: None,
        error_message: None,
        text: String::new(),
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
    }
}

fn failed_summary(
    summary_id: &str,
    video_id: &str,
    source_kind: &str,
    source_record_id: &str,
    source_language: &str,
    created_at: &str,
    updated_at: &str,
    error: String,
) -> SummaryRecord {
    SummaryRecord {
        id: summary_id.to_string(),
        video_id: video_id.to_string(),
        source_kind: source_kind.to_string(),
        source_record_id: source_record_id.to_string(),
        source_language: source_language.to_string(),
        status: "failed".to_string(),
        output_text_path: None,
        error_message: Some(error),
        text: String::new(),
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
    }
}

fn spawn_summary_job(
    app_handle: AppHandle,
    storage: Arc<Storage>,
    video_id: String,
    summary_id: String,
    source_kind: String,
    source_record_id: String,
    source_language: String,
    source_label: String,
    source_text: String,
    created_at: String,
) {
    thread::spawn(move || {
        let config = match load_translation_config(&storage, "summary") {
            Ok(value) => value,
            Err(error) => {
                let failed = failed_summary(
                    &summary_id,
                    &video_id,
                    &source_kind,
                    &source_record_id,
                    &source_language,
                    &created_at,
                    &timestamp_now(),
                    error,
                );
                let _ = storage.upsert_summary(&failed);
                emit_summary_progress(&app_handle, &video_id, &failed);
                return;
            }
        };

        let client = match Client::builder()
            .timeout(Duration::from_secs(TRANSLATION_REQUEST_TIMEOUT_SECS))
            .build()
        {
            Ok(value) => value,
            Err(error) => {
                let failed = failed_summary(
                    &summary_id,
                    &video_id,
                    &source_kind,
                    &source_record_id,
                    &source_language,
                    &created_at,
                    &timestamp_now(),
                    format!("Failed to initialize Azure OpenAI client: {error}"),
                );
                let _ = storage.upsert_summary(&failed);
                emit_summary_progress(&app_handle, &video_id, &failed);
                return;
            }
        };

        let summary_text = match summarize_text(
            &client,
            &config,
            &source_label,
            &source_language,
            &source_text,
        ) {
            Ok(value) => value,
            Err(error) => {
                let failed = failed_summary(
                    &summary_id,
                    &video_id,
                    &source_kind,
                    &source_record_id,
                    &source_language,
                    &created_at,
                    &timestamp_now(),
                    error,
                );
                let _ = storage.upsert_summary(&failed);
                emit_summary_progress(&app_handle, &video_id, &failed);
                return;
            }
        };

        let output_path = build_summary_path(
            &storage,
            &video_id,
            &source_kind,
            &source_language,
            &created_at,
        );
        if let Err(error) = write_text_file(&output_path, &summary_text) {
            let failed = failed_summary(
                &summary_id,
                &video_id,
                &source_kind,
                &source_record_id,
                &source_language,
                &created_at,
                &timestamp_now(),
                error,
            );
            let _ = storage.upsert_summary(&failed);
            emit_summary_progress(&app_handle, &video_id, &failed);
            return;
        }

        let completed = SummaryRecord {
            id: summary_id,
            video_id: video_id.clone(),
            source_kind,
            source_record_id,
            source_language,
            status: "completed".to_string(),
            output_text_path: Some(output_path.to_string_lossy().to_string()),
            error_message: None,
            text: summary_text,
            created_at,
            updated_at: timestamp_now(),
        };
        let _ = storage.upsert_summary(&completed);
        emit_summary_progress(&app_handle, &video_id, &completed);
    });
}

fn spawn_translation_job(
    app_handle: AppHandle,
    storage: Arc<Storage>,
    video_id: String,
    transcript: TranscriptRecord,
    translation_id: String,
    translation_created_at: String,
    start_chunk_index: usize,
    existing_partial_text: String,
    initial_note: String,
) {
    thread::spawn(move || {
        let started_at = Instant::now();
        let config = match load_translation_config(&storage, "translation") {
            Ok(value) => value,
            Err(error) => {
                let failed = failed_translation(
                    &translation_id,
                    &video_id,
                    &transcript.id,
                    "Not configured",
                    &translation_created_at,
                    &timestamp_now(),
                    None,
                    Some(progress_state(0, 1, "Translation setup failed")),
                    error.clone(),
                );
                let mut failed = failed;
                failed.duration_ms = Some(started_at.elapsed().as_millis() as u64);
                failed.next_chunk_index = start_chunk_index as u32;
                let _ = storage.upsert_translation(&failed);
                emit_translation_progress(&app_handle, &video_id, &failed);
                let _ =
                    update_video_status(&app_handle, &storage, &video_id, "failed", Some(error));
                return;
            }
        };

        let chunks = split_text_for_translation(&transcript.text, TRANSLATION_CHUNK_LIMIT);
        if chunks.is_empty() {
            let error = "Transcript is empty; nothing to translate.".to_string();
            let failed = failed_translation(
                &translation_id,
                &video_id,
                &transcript.id,
                &config.model,
                &translation_created_at,
                &timestamp_now(),
                None,
                Some(progress_state(0, 1, "Translation failed")),
                error.clone(),
            );
            let mut failed = failed;
            failed.duration_ms = Some(started_at.elapsed().as_millis() as u64);
            failed.next_chunk_index = start_chunk_index as u32;
            let _ = storage.upsert_translation(&failed);
            emit_translation_progress(&app_handle, &video_id, &failed);
            let _ = update_video_status(&app_handle, &storage, &video_id, "failed", Some(error));
            return;
        }

        let client = match Client::builder()
            .timeout(Duration::from_secs(TRANSLATION_REQUEST_TIMEOUT_SECS))
            .build()
        {
            Ok(value) => value,
            Err(error) => {
                let message = format!("Failed to initialize Azure OpenAI client: {error}");
                let failed = failed_translation(
                    &translation_id,
                    &video_id,
                    &transcript.id,
                    &config.model,
                    &translation_created_at,
                    &timestamp_now(),
                    None,
                    Some(progress_state(0, chunks.len() as u32, "Translation setup failed")),
                    message.clone(),
                );
                let mut failed = failed;
                failed.duration_ms = Some(started_at.elapsed().as_millis() as u64);
                failed.next_chunk_index = start_chunk_index as u32;
                let _ = storage.upsert_translation(&failed);
                emit_translation_progress(&app_handle, &video_id, &failed);
                let _ =
                    update_video_status(&app_handle, &storage, &video_id, "failed", Some(message));
                return;
            }
        };

        let (partial_path, final_path) =
            build_translation_paths(&storage, &video_id, &config.model, &translation_created_at);
        let partial_path_string = partial_path.to_string_lossy().to_string();
        let final_path_string = final_path.to_string_lossy().to_string();
        let mut queued = running_translation(
            &translation_id,
            &video_id,
            &transcript.id,
            &config.model,
            Some(partial_path_string.clone()),
            Some(progress_state(
                start_chunk_index as u32,
                chunks.len() as u32,
                if start_chunk_index > 0 {
                    format!("Resuming at chunk {} of {}", start_chunk_index + 1, chunks.len())
                } else {
                    format!("Queued {} chunks", chunks.len())
                },
            )),
            &translation_created_at,
            &timestamp_now(),
        );
        queued.text = existing_partial_text.clone();
        queued.next_chunk_index = start_chunk_index as u32;
        let _ = storage.upsert_translation(&queued);
        emit_translation_progress(&app_handle, &video_id, &queued);

        let mut accumulated_text = existing_partial_text;
        for (index, chunk) in chunks.iter().enumerate().skip(start_chunk_index) {
            match translate_chunk(&client, &config, chunk, index, chunks.len()) {
                Ok(text) => {
                    let joined = if accumulated_text.is_empty() {
                        text
                    } else {
                        format!("{accumulated_text}\n\n{text}")
                    };
                    if let Err(error) = write_text_file(&partial_path, &joined) {
                        let failed = failed_translation(
                            &translation_id,
                            &video_id,
                            &transcript.id,
                            &config.model,
                            &translation_created_at,
                            &timestamp_now(),
                            Some(partial_path_string.clone()),
                            Some(progress_state(
                                (index + 1) as u32,
                                chunks.len() as u32,
                                "Saving partial translation failed",
                            )),
                            error.clone(),
                        );
                        let mut failed = failed;
                        failed.duration_ms = Some(started_at.elapsed().as_millis() as u64);
                        failed.next_chunk_index = (index + 1) as u32;
                        let _ = storage.upsert_translation(&failed);
                        emit_translation_progress(&app_handle, &video_id, &failed);
                        let _ = update_video_status(
                            &app_handle,
                            &storage,
                            &video_id,
                            "failed",
                            Some(error),
                        );
                        return;
                    }

                    let mut partial = running_translation(
                        &translation_id,
                        &video_id,
                        &transcript.id,
                        &config.model,
                        Some(partial_path_string.clone()),
                        Some(progress_state(
                            (index + 1) as u32,
                            chunks.len() as u32,
                            format!(
                                "Translated {} of {} chunks",
                                index + 1,
                                chunks.len()
                            ),
                        )),
                        &translation_created_at,
                        &timestamp_now(),
                    );
                    partial.text = joined.clone();
                    partial.next_chunk_index = (index + 1) as u32;
                    let _ = storage.upsert_translation(&partial);
                    emit_translation_progress(&app_handle, &video_id, &partial);
                    accumulated_text = joined;
                }
                Err(error) => {
                    let mut failed = failed_translation(
                        &translation_id,
                        &video_id,
                        &transcript.id,
                        &config.model,
                        &translation_created_at,
                        &timestamp_now(),
                        Some(partial_path_string.clone()),
                        Some(progress_state(
                            index as u32,
                            chunks.len() as u32,
                            format!(
                                "Translation stopped at chunk {} of {}",
                                index + 1,
                                chunks.len()
                            ),
                        )),
                        error.clone(),
                    );
                    failed.duration_ms = Some(started_at.elapsed().as_millis() as u64);
                    failed.next_chunk_index = index as u32;
                    failed.text = read_text_file(&failed.partial_output_text_path);
                    let _ = storage.upsert_translation(&failed);
                    emit_translation_progress(&app_handle, &video_id, &failed);
                    let _ = update_video_status(
                        &app_handle,
                        &storage,
                        &video_id,
                        "failed",
                        Some(format!(
                            "Transcript imported, but translation failed: {error}"
                        )),
                    );
                    return;
                }
            }
        }

        let final_text = accumulated_text;
        if let Err(error) = write_text_file(&final_path, &final_text) {
            let failed = failed_translation(
                &translation_id,
                &video_id,
                &transcript.id,
                &config.model,
                &translation_created_at,
                &timestamp_now(),
                Some(partial_path_string),
                Some(progress_state(
                    chunks.len() as u32,
                    chunks.len() as u32,
                    "Finalizing translation failed",
                )),
                error.clone(),
            );
            let mut failed = failed;
            failed.duration_ms = Some(started_at.elapsed().as_millis() as u64);
            failed.next_chunk_index = chunks.len() as u32;
            let _ = storage.upsert_translation(&failed);
            emit_translation_progress(&app_handle, &video_id, &failed);
            let _ = update_video_status(&app_handle, &storage, &video_id, "failed", Some(error));
            return;
        }

        let _ = fs::remove_file(&partial_path);

        let completed = TranslationRecord {
            id: translation_id,
            video_id: video_id.clone(),
            transcript_id: transcript.id,
            target_language: DEFAULT_TARGET_LANGUAGE.to_string(),
            model_name: config.model,
            prompt_profile: "default".to_string(),
            status: "completed".to_string(),
            output_text_path: Some(final_path_string),
            partial_output_text_path: None,
            error_message: None,
            progress: Some(progress_state(
                chunks.len() as u32,
                chunks.len() as u32,
                "Translation ready",
            )),
            next_chunk_index: chunks.len() as u32,
            word_count: Some(count_words(&final_text)),
            duration_ms: Some(started_at.elapsed().as_millis() as u64),
            text: final_text,
            created_at: translation_created_at,
            updated_at: timestamp_now(),
        };

        let _ = storage.upsert_translation(&completed);
        emit_translation_progress(&app_handle, &video_id, &completed);
        let _ = update_video_status(
            &app_handle,
            &storage,
            &video_id,
            "completed",
            Some(initial_note),
        );
    });
}

fn queue_translation_job(
    app_handle: &AppHandle,
    storage: &Arc<Storage>,
    video_id: &str,
    transcript: &TranscriptRecord,
    note: String,
) {
    let translation_id = format!("translation-{}", Uuid::new_v4());
    let translation_created_at = timestamp_now();
    let model_name = load_translation_config(storage, "translation")
        .map(|config| config.model)
        .unwrap_or_else(|_| "Not configured".to_string());
    let (partial_path, _) =
        build_translation_paths(storage, video_id, &model_name, &translation_created_at);
    let running = running_translation(
        &translation_id,
        video_id,
        &transcript.id,
        &model_name,
        Some(partial_path.to_string_lossy().to_string()),
        Some(progress_state(0, 1, "Preparing translation")),
        &translation_created_at,
        &translation_created_at,
    );

    let _ = storage.upsert_translation(&running);
    emit_translation_progress(app_handle, video_id, &running);
    let _ = update_video_status(app_handle, storage, video_id, "translating", Some(note.clone()));
    spawn_translation_job(
        app_handle.clone(),
        Arc::clone(storage),
        video_id.to_string(),
        transcript.clone(),
        translation_id,
        translation_created_at,
        0,
        String::new(),
        note,
    );
}

fn mark_translation_interrupted(
    app_handle: &AppHandle,
    storage: &Arc<Storage>,
    translation: &TranslationRecord,
    note: &str,
) {
    let mut failed = translation.clone();
    failed.status = "failed".to_string();
    failed.error_message = Some(note.to_string());
    failed.progress = Some(progress_state(
        failed.next_chunk_index,
        failed.progress.as_ref().map(|value| value.total).unwrap_or(1),
        "Translation interrupted",
    ));
    failed.text = read_text_file(&failed.partial_output_text_path);
    failed.updated_at = timestamp_now();
    let _ = storage.upsert_translation(&failed);
    emit_translation_progress(app_handle, &failed.video_id, &failed);
    let _ = update_video_status(
        app_handle,
        storage,
        &failed.video_id,
        "transcript_ready",
        Some(note.to_string()),
    );
}

fn mark_transcript_interrupted(
    app_handle: &AppHandle,
    storage: &Arc<Storage>,
    transcript: &TranscriptRecord,
    note: &str,
) {
    let mut failed = transcript.clone();
    failed.fetch_status = "failed".to_string();
    failed.fetch_error = Some(note.to_string());
    failed.progress = Some(progress_state(
        0,
        TRANSCRIPT_PROGRESS_TOTAL_STEPS,
        "Transcript interrupted",
    ));
    failed.updated_at = timestamp_now();
    let _ = storage.upsert_transcript(&failed);
    emit_transcript_progress(app_handle, &failed.video_id, &failed);
    let _ = update_video_status(app_handle, storage, &failed.video_id, "failed", Some(note.to_string()));
}

fn finalize_resumed_translation(
    app_handle: &AppHandle,
    storage: &Arc<Storage>,
    translation: &TranslationRecord,
    final_text: String,
    note: String,
) {
    let final_path = build_translation_paths(
        storage,
        &translation.video_id,
        &translation.model_name,
        &translation.created_at,
    )
    .1;

    if let Err(error) = write_text_file(&final_path, &final_text) {
        mark_translation_interrupted(
            app_handle,
            storage,
            translation,
            &format!("Failed to finalize recovered translation: {error}"),
        );
        return;
    }

    if let Some(partial_path) = &translation.partial_output_text_path {
        let _ = fs::remove_file(partial_path);
    }

    let completed = TranslationRecord {
        id: translation.id.clone(),
        video_id: translation.video_id.clone(),
        transcript_id: translation.transcript_id.clone(),
        target_language: translation.target_language.clone(),
        model_name: translation.model_name.clone(),
        prompt_profile: translation.prompt_profile.clone(),
        status: "completed".to_string(),
        output_text_path: Some(final_path.to_string_lossy().to_string()),
        partial_output_text_path: None,
        error_message: None,
        progress: Some(progress_state(
            translation.progress.as_ref().map(|value| value.total).unwrap_or(1),
            translation.progress.as_ref().map(|value| value.total).unwrap_or(1),
            "Translation ready",
        )),
        next_chunk_index: translation.progress.as_ref().map(|value| value.total).unwrap_or(1),
        word_count: Some(count_words(&final_text)),
        duration_ms: translation.duration_ms,
        text: final_text,
        created_at: translation.created_at.clone(),
        updated_at: timestamp_now(),
    };

    let _ = storage.upsert_translation(&completed);
    emit_translation_progress(app_handle, &completed.video_id, &completed);
    let _ = update_video_status(app_handle, storage, &completed.video_id, "completed", Some(note));
}

fn resume_translation_from_checkpoint(
    app_handle: &AppHandle,
    storage: &Arc<Storage>,
    translation: &TranslationRecord,
    transcript: &TranscriptRecord,
    note: String,
) -> Result<(), String> {
    load_translation_config(storage, "translation")?;

    let chunks = split_text_for_translation(&transcript.text, TRANSLATION_CHUNK_LIMIT);
    if chunks.is_empty() {
        return Err("Translation interrupted because the transcript became empty.".to_string());
    }

    let partial_text = read_text_file(&translation.partial_output_text_path);
    let mut start_chunk_index = translation.next_chunk_index.min(chunks.len() as u32) as usize;
    if start_chunk_index > 0 && partial_text.trim().is_empty() {
        start_chunk_index = 0;
    }

    if start_chunk_index >= chunks.len() {
        finalize_resumed_translation(
            app_handle,
            storage,
            translation,
            partial_text,
            "Recovered completed translation after app restart.".to_string(),
        );
        return Ok(());
    }

    let _ = update_video_status(
        app_handle,
        storage,
        &translation.video_id,
        "translating",
        Some(note.clone()),
    );
    spawn_translation_job(
        app_handle.clone(),
        Arc::clone(storage),
        translation.video_id.clone(),
        transcript.clone(),
        translation.id.clone(),
        translation.created_at.clone(),
        start_chunk_index,
        partial_text,
        note,
    );

    Ok(())
}

fn resume_incomplete_translations(app_handle: &AppHandle, storage: &Arc<Storage>) {
    let incomplete = match storage.list_incomplete_translations() {
        Ok(value) => value,
        Err(_) => return,
    };

    for translation in incomplete {
        let detail = match storage.get_video_detail(&translation.video_id) {
            Ok(value) => value,
            Err(_) => {
                mark_translation_interrupted(
                    app_handle,
                    storage,
                    &translation,
                    "Translation interrupted because the video detail could not be reloaded.",
                );
                continue;
            }
        };

        let Some(transcript) = detail.transcript else {
            mark_translation_interrupted(
                app_handle,
                storage,
                &translation,
                "Translation interrupted because the transcript is no longer available.",
            );
            continue;
        };

        if transcript.id != translation.transcript_id
            || transcript.fetch_status != "completed"
            || transcript.text.trim().is_empty()
        {
            mark_translation_interrupted(
                app_handle,
                storage,
                &translation,
                "Translation interrupted because the transcript is not ready for recovery.",
            );
            continue;
        }
        let note = if translation_is_stale(&translation.updated_at) {
            "Recovered stalled translation after app restart.".to_string()
        } else {
            "Recovered unfinished translation after app restart.".to_string()
        };
        if let Err(error) =
            resume_translation_from_checkpoint(app_handle, storage, &translation, &transcript, note)
        {
            mark_translation_interrupted(app_handle, storage, &translation, &error);
        }
    }
}

fn mark_incomplete_transcripts_retryable(app_handle: &AppHandle, storage: &Arc<Storage>) {
    let incomplete = match storage.list_incomplete_transcripts() {
        Ok(value) => value,
        Err(_) => return,
    };

    for transcript in incomplete {
        mark_transcript_interrupted(
            app_handle,
            storage,
            &transcript,
            "Transcript fetch was interrupted. Retry to continue.",
        );
    }
}

fn spawn_transcript_job(
    app_handle: AppHandle,
    storage: Arc<Storage>,
    local_id: String,
    youtube_video_id: String,
    url: String,
    metadata: YtDlpMetadata,
    created_at: String,
    auto_translate: bool,
) {
    thread::spawn(move || {
        let running_transcript = transcript_placeholder(
            &local_id,
            &created_at,
            &timestamp_now(),
            "running",
            None,
            Some(progress_state(
                1,
                TRANSCRIPT_PROGRESS_TOTAL_STEPS,
                "Preparing transcript fetch",
            )),
        );
        let _ = storage.upsert_transcript(&running_transcript);
        emit_transcript_progress(&app_handle, &local_id, &running_transcript);

        match fetch_transcript(
            &app_handle,
            &storage,
            &local_id,
            &youtube_video_id,
            &url,
            &metadata,
            &created_at,
            &timestamp_now(),
        ) {
            Ok((transcript, warning)) => {
                let _ = storage.upsert_transcript(&transcript);
                emit_transcript_progress(&app_handle, &local_id, &transcript);

                let note = match (auto_translate, warning) {
                    (true, Some(detail)) => format!(
                        "Metadata and transcript imported. Translation running in background. Partial subtitle warning: {detail}"
                    ),
                    (true, None) => {
                        "Metadata and transcript imported. Translation running in background."
                            .to_string()
                    }
                    (false, Some(detail)) => {
                        format!("Metadata and transcript imported. Partial subtitle warning: {detail}")
                    }
                    (false, None) => "Metadata and transcript imported.".to_string(),
                };

                if auto_translate {
                    queue_translation_job(&app_handle, &storage, &local_id, &transcript, note);
                } else {
                    let _ =
                        update_video_status(&app_handle, &storage, &local_id, "transcript_ready", Some(note));
                }
            }
            Err(error) => {
                let updated_at = timestamp_now();
                let failed_transcript =
                    failure_transcript(&local_id, &created_at, &updated_at, error.clone());
                let _ = storage.upsert_transcript(&failed_transcript);
                emit_transcript_progress(&app_handle, &local_id, &failed_transcript);
                let failed_video = imported_video_record(
                    &local_id,
                    youtube_video_id,
                    &url,
                    Some(&metadata),
                    "failed",
                    Some(error),
                    &created_at,
                    &updated_at,
                );
                let _ = storage.upsert_video(&failed_video);
                emit_video_progress(&app_handle, &failed_video);
                let _ = storage.delete_translations_for_video(&local_id);
            }
        }
    });
}

fn map_video_row(row: &Row<'_>) -> rusqlite::Result<VideoRecord> {
    Ok(VideoRecord {
        id: row.get(0)?,
        youtube_url: row.get(1)?,
        youtube_video_id: row.get(2)?,
        title: row.get(3)?,
        channel_name: row.get(4)?,
        thumbnail_url: row.get(5)?,
        duration_seconds: row.get(6)?,
        playback_position_seconds: row.get(7)?,
        status: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
        last_opened_at: row.get(11)?,
        library_state: row.get(12)?,
        deleted_at: row.get(13)?,
        notes: row.get(14)?,
    })
}

fn map_transcript_row(row: &Row<'_>) -> rusqlite::Result<TranscriptRecord> {
    Ok(TranscriptRecord {
        id: row.get(0)?,
        video_id: row.get(1)?,
        source_type: row.get(2)?,
        source_language: row.get(3)?,
        raw_vtt_path: row.get(4)?,
        clean_text_path: row.get(5)?,
        fetch_status: row.get(6)?,
        fetch_error: row.get(7)?,
        progress: match (row.get(8)?, row.get(9)?, row.get(10)?) {
            (Some(current), Some(total), Some(label)) => Some(ProgressState {
                current,
                total,
                label,
            }),
            _ => None,
        },
        word_count: row.get(11)?,
        duration_ms: row.get::<_, Option<i64>>(12)?.map(|value| value as u64),
        text: String::new(),
        timed_segments: Vec::new(),
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

fn map_translation_row(row: &Row<'_>) -> rusqlite::Result<TranslationRecord> {
    Ok(TranslationRecord {
        id: row.get(0)?,
        video_id: row.get(1)?,
        transcript_id: row.get(2)?,
        target_language: row.get(3)?,
        model_name: row.get(4)?,
        prompt_profile: row.get(5)?,
        status: row.get(6)?,
        output_text_path: row.get(7)?,
        partial_output_text_path: row.get(8)?,
        error_message: row.get(9)?,
        progress: match (row.get(10)?, row.get(11)?, row.get(12)?) {
            (Some(current), Some(total), Some(label)) => Some(ProgressState {
                current,
                total,
                label,
            }),
            _ => None,
        },
        next_chunk_index: row.get::<_, Option<i64>>(13)?.unwrap_or(0).max(0) as u32,
        word_count: row.get(14)?,
        duration_ms: row.get::<_, Option<i64>>(15)?.map(|value| value as u64),
        text: String::new(),
        created_at: row.get(16)?,
        updated_at: row.get(17)?,
    })
}

fn map_summary_row(row: &Row<'_>) -> rusqlite::Result<SummaryRecord> {
    Ok(SummaryRecord {
        id: row.get(0)?,
        video_id: row.get(1)?,
        source_kind: row.get(2)?,
        source_record_id: row.get(3)?,
        source_language: row.get(4)?,
        status: row.get(5)?,
        output_text_path: row.get(6)?,
        error_message: row.get(7)?,
        text: String::new(),
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn map_note_row(row: &Row<'_>) -> rusqlite::Result<NoteRecord> {
    Ok(NoteRecord {
        id: row.get(0)?,
        video_id: row.get(1)?,
        timestamp_seconds: row.get::<_, i64>(2)?.max(0) as u32,
        content: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

#[tauri::command]
fn list_videos(state: State<'_, AppState>) -> Result<Vec<VideoRecord>, String> {
    state.storage.list_videos()
}

#[tauri::command]
fn get_app_settings(state: State<'_, AppState>) -> Result<AppSettingsPayload, String> {
    hydrate_app_settings(state.storage.get_app_settings()?)
}

#[tauri::command]
fn save_app_settings(
    settings: AppSettingsPayload,
    state: State<'_, AppState>,
) -> Result<AppSettingsPayload, String> {
    save_app_settings_payload(&state.storage, settings)
}

#[tauri::command]
fn get_video_detail(video_id: String, state: State<'_, AppState>) -> Result<VideoDetail, String> {
    state.storage.get_video_detail(&video_id)
}

#[tauri::command]
fn update_video_playback_position(
    video_id: String,
    playback_position_seconds: u32,
    state: State<'_, AppState>,
) -> Result<VideoRecord, String> {
    state
        .storage
        .update_video_playback_position(&video_id, playback_position_seconds)
}

#[tauri::command]
fn create_note(
    video_id: String,
    timestamp_seconds: u32,
    content: String,
    state: State<'_, AppState>,
) -> Result<NoteRecord, String> {
    state
        .storage
        .create_note(&video_id, timestamp_seconds, &content)
}

#[tauri::command]
fn delete_note(note_id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.storage.delete_note(&note_id)
}

#[tauri::command]
fn trash_video(video_id: String, state: State<'_, AppState>) -> Result<VideoRecord, String> {
    let deleted_at = timestamp_now();
    state
        .storage
        .update_video_library_state(&video_id, "deleted", Some(&deleted_at))
}

#[tauri::command]
fn restore_video(video_id: String, state: State<'_, AppState>) -> Result<VideoRecord, String> {
    state
        .storage
        .update_video_library_state(&video_id, "done", None)
}

#[tauri::command]
fn mark_video_done(video_id: String, state: State<'_, AppState>) -> Result<VideoRecord, String> {
    state
        .storage
        .update_video_library_state(&video_id, "done", None)
}

#[tauri::command]
fn mark_video_new(video_id: String, state: State<'_, AppState>) -> Result<VideoRecord, String> {
    state
        .storage
        .update_video_library_state(&video_id, "new", None)
}

#[tauri::command]
fn open_url_in_browser(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("URL is required.".to_string());
    }

    let parsed = Url::parse(trimmed).map_err(|error| format!("Invalid URL: {error}"))?;
    match parsed.scheme() {
        "http" | "https" => {}
        _ => return Err("Only http and https URLs can be opened.".to_string()),
    }

    Command::new("open")
        .arg(trimmed)
        .status()
        .map_err(|error| format!("Failed to launch browser: {error}"))
        .and_then(|status| {
            if status.success() {
                Ok(())
            } else {
                Err(format!("Browser exited with status {status}."))
            }
        })
}

#[tauri::command]
fn import_video(
    url: String,
    auto_translate: bool,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let trimmed_url = url.trim();
    if trimmed_url.is_empty() {
        return Err("Please paste a YouTube URL.".to_string());
    }

    let extracted_video_id = extract_youtube_video_id(trimmed_url).ok_or_else(|| {
        "Unsupported YouTube URL. Please use a standard watch, short, or youtu.be link.".to_string()
    })?;

    if state
        .storage
        .find_video_by_youtube_video_id(&extracted_video_id)?
        .is_some()
    {
        return Err("This video already exist".to_string());
    }

    let metadata = fetch_video_metadata(trimmed_url)?;
    let youtube_video_id = metadata
        .id
        .clone()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| extracted_video_id.clone());

    if youtube_video_id != extracted_video_id
        && state
            .storage
            .find_video_by_youtube_video_id(&youtube_video_id)?
            .is_some()
    {
        return Err("This video already exist".to_string());
    }

    let created_at = timestamp_now();
    let local_id = Uuid::new_v4().to_string();
    let initial_video = imported_video_record(
        &local_id,
        youtube_video_id.clone(),
        trimmed_url,
        Some(&metadata),
        "fetching_transcript",
        Some("Fetching transcript in background.".to_string()),
        &created_at,
        &created_at,
    );
    let initial_transcript =
        transcript_placeholder(
            &local_id,
            &created_at,
            &created_at,
            "pending",
            None,
            Some(progress_state(0, TRANSCRIPT_PROGRESS_TOTAL_STEPS, "Queued for transcript fetch")),
        );

    state.storage.upsert_video(&initial_video)?;
    state.storage.upsert_transcript(&initial_transcript)?;
    emit_video_progress(&app_handle, &initial_video);
    emit_transcript_progress(&app_handle, &local_id, &initial_transcript);

    let storage = Arc::clone(&state.storage);
    spawn_transcript_job(
        app_handle,
        storage,
        local_id,
        youtube_video_id,
        trimmed_url.to_string(),
        metadata,
        created_at,
        auto_translate,
    );

    Ok(serde_json::json!({ "video": initial_video }))
}

#[tauri::command]
fn retry_transcript_fetch(
    video_id: String,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let detail = state.storage.get_video_detail(&video_id)?;
    let transcript = detail
        .transcript
        .ok_or_else(|| "Transcript record is not available.".to_string())?;

    if transcript.fetch_status == "pending" || transcript.fetch_status == "running" {
        return Err("Transcript fetch is already running.".to_string());
    }

    let youtube_video_id = detail
        .video
        .youtube_video_id
        .clone()
        .or_else(|| extract_youtube_video_id(&detail.video.youtube_url))
        .ok_or_else(|| "This video is missing a valid YouTube ID.".to_string())?;
    let metadata = fetch_video_metadata(&detail.video.youtube_url)?;
    let updated_at = timestamp_now();

    let retrying_video = imported_video_record(
        &detail.video.id,
        youtube_video_id.clone(),
        &detail.video.youtube_url,
        Some(&metadata),
        "fetching_transcript",
        Some("Retrying transcript fetch in background.".to_string()),
        &detail.video.created_at,
        &updated_at,
    );
    state.storage.upsert_video(&retrying_video)?;
    emit_video_progress(&app_handle, &retrying_video);

    let queued_transcript = transcript_placeholder(
        &detail.video.id,
        &transcript.created_at,
        &updated_at,
        "pending",
        None,
        Some(progress_state(0, TRANSCRIPT_PROGRESS_TOTAL_STEPS, "Queued for transcript fetch")),
    );
    state.storage.upsert_transcript(&queued_transcript)?;
    emit_transcript_progress(&app_handle, &detail.video.id, &queued_transcript);

    let storage = Arc::clone(&state.storage);
    spawn_transcript_job(
        app_handle,
        storage,
        detail.video.id.clone(),
        youtube_video_id,
        detail.video.youtube_url.clone(),
        metadata,
        transcript.created_at,
        false,
    );

    Ok(())
}

#[tauri::command]
fn start_translation(
    video_id: String,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let detail = state.storage.get_video_detail(&video_id)?;
    let transcript = detail
        .transcript
        .ok_or_else(|| "Transcript is not ready yet.".to_string())?;

    if transcript.fetch_status != "completed" || transcript.text.trim().is_empty() {
        return Err("Transcript is not ready yet.".to_string());
    }

    let stale_running: Vec<_> = detail
        .translations
        .iter()
        .filter(|translation| {
            (translation.status == "pending" || translation.status == "running")
                && translation_is_stale(&translation.updated_at)
        })
        .cloned()
        .collect();

    let active_running = detail
        .translations
        .iter()
        .any(|translation| {
            (translation.status == "pending" || translation.status == "running")
                && !translation_is_stale(&translation.updated_at)
        });

    if active_running {
        return Err("Translation is already running.".to_string());
    }

    if let Some(resumable) = stale_running.first() {
        for translation in stale_running.iter().skip(1) {
            mark_translation_interrupted(
                &app_handle,
                &state.storage,
                translation,
                "Translation was superseded by a newer recovery attempt.",
            );
        }

        resume_translation_from_checkpoint(
            &app_handle,
            &state.storage,
            resumable,
            &transcript,
            "Resuming translation from the saved checkpoint.".to_string(),
        )?;
        return Ok(());
    }

    for translation in stale_running {
        mark_translation_interrupted(
            &app_handle,
            &state.storage,
            &translation,
            "Translation was marked stale and stopped. Start it again to resume from the saved checkpoint.",
        );
    }

    queue_translation_job(
        &app_handle,
        &state.storage,
        &video_id,
        &transcript,
        "Translation running in background.".to_string(),
    );

    Ok(())
}

#[tauri::command]
fn generate_summaries(
    video_id: String,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let detail = state.storage.get_video_detail(&video_id)?;
    let transcript = detail
        .transcript
        .ok_or_else(|| "Transcript is not ready yet.".to_string())?;

    if transcript.fetch_status != "completed" || transcript.text.trim().is_empty() {
        return Err("Transcript is not ready yet.".to_string());
    }

    state.storage.delete_summaries_for_video(&video_id)?;

    let created_at = timestamp_now();
    let transcript_summary_id = format!("summary-{video_id}-transcript");
    let transcript_summary = summary_placeholder(
        &transcript_summary_id,
        &video_id,
        "transcript",
        &transcript.id,
        &transcript.source_language,
        &created_at,
        &created_at,
    );
    state.storage.upsert_summary(&transcript_summary)?;
    emit_summary_progress(&app_handle, &video_id, &transcript_summary);

    let storage = Arc::clone(&state.storage);
    spawn_summary_job(
        app_handle.clone(),
        Arc::clone(&storage),
        video_id.clone(),
        transcript_summary_id,
        "transcript".to_string(),
        transcript.id.clone(),
        transcript.source_language.clone(),
        "transcript".to_string(),
        transcript.text.clone(),
        created_at.clone(),
    );

    let transcript_language = normalize_language_tag(&transcript.source_language);
    let translation = detail
        .translations
        .iter()
        .find(|candidate| !candidate.text.trim().is_empty())
        .cloned();

    if let Some(translation) = translation {
        let translation_language = normalize_language_tag(&translation.target_language);
        if translation_language != transcript_language {
            let translation_summary_id = format!("summary-{}", translation.id);
            let translation_created_at = timestamp_now();
            let translation_summary = summary_placeholder(
                &translation_summary_id,
                &video_id,
                "translation",
                &translation.id,
                &translation.target_language,
                &translation_created_at,
                &translation_created_at,
            );
            state.storage.upsert_summary(&translation_summary)?;
            emit_summary_progress(&app_handle, &video_id, &translation_summary);

            spawn_summary_job(
                app_handle,
                storage,
                video_id,
                translation_summary_id,
                "translation".to_string(),
                translation.id,
                translation.target_language,
                "translation".to_string(),
                translation.text,
                translation_created_at,
            );
        }
    }

    Ok(())
}

pub fn run() {
    let storage = Storage::open().expect("failed to initialize local storage");

    #[cfg(debug_assertions)]
    let builder = tauri::Builder::default().manage(AppState {
        storage: Arc::new(storage),
    });

    #[cfg(not(debug_assertions))]
    let builder = tauri::Builder::default()
        .manage(AppState {
            storage: Arc::new(storage),
        })
        .plugin(tauri_plugin_localhost::Builder::new(LOCALHOST_PLUGIN_PORT).build());

    builder
        .setup(|app| {
            let state = app.state::<AppState>();
            mark_incomplete_transcripts_retryable(&app.handle().clone(), &state.storage);
            resume_incomplete_translations(&app.handle().clone(), &state.storage);

            let window_url = if cfg!(debug_assertions) {
                WebviewUrl::External("http://localhost:1420".parse().expect("invalid dev URL"))
            } else {
                WebviewUrl::External(
                    format!("http://localhost:{LOCALHOST_PLUGIN_PORT}")
                        .parse()
                        .expect("invalid localhost plugin URL"),
                )
            };

            WebviewWindowBuilder::new(app, "main", window_url)
                .title("YouClip")
                .inner_size(1440.0, 960.0)
                .resizable(true)
                .build()?;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_app_settings,
            save_app_settings,
            list_videos,
            get_video_detail,
            import_video,
            retry_transcript_fetch,
            start_translation,
            generate_summaries,
            create_note,
            delete_note,
            update_video_playback_position,
            trash_video,
            restore_video,
            mark_video_done,
            mark_video_new,
            open_url_in_browser
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::{
        clean_vtt, extract_youtube_video_id, parse_vtt_timed_segments, split_text_for_translation,
    };

    #[test]
    fn extracts_supported_youtube_urls() {
        assert_eq!(
            extract_youtube_video_id("https://www.youtube.com/watch?v=mZzhfPle9QU"),
            Some("mZzhfPle9QU".to_string())
        );
        assert_eq!(
            extract_youtube_video_id("https://youtu.be/mZzhfPle9QU"),
            Some("mZzhfPle9QU".to_string())
        );
        assert_eq!(
            extract_youtube_video_id("https://www.youtube.com/shorts/mZzhfPle9QU"),
            Some("mZzhfPle9QU".to_string())
        );
    }

    #[test]
    fn splits_long_text_without_losing_content() {
        let input = "alpha ".repeat(700);
        let chunks = split_text_for_translation(&input, 500);

        assert!(chunks.len() > 1);
        assert_eq!(chunks.join(""), input.trim());
    }

    #[test]
    fn cleans_basic_vtt_content() {
        let vtt = "WEBVTT\n\n00:00:00.000 --> 00:00:02.000\n<c.green>Hello</c>\n\n00:00:02.000 --> 00:00:03.500\nHello\nworld";
        assert_eq!(clean_vtt(vtt), "Hello\nworld");
    }

    #[test]
    fn parses_basic_vtt_timed_segments() {
        let vtt = "WEBVTT\n\n00:00:00.200 --> 00:00:01.700 align:start\n<c.green>Hello</c>\nthere\n\n00:00:03.000 --> 00:00:04.000\nworld\n";
        let segments = parse_vtt_timed_segments(vtt);

        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].start_seconds, 0);
        assert_eq!(segments[0].end_seconds, 2);
        assert_eq!(segments[0].text, "Hello there");
        assert_eq!(segments[1].start_seconds, 3);
        assert_eq!(segments[1].end_seconds, 4);
        assert_eq!(segments[1].text, "world");
    }
}
