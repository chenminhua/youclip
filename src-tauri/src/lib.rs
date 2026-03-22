use std::{
    collections::HashMap,
    error::Error,
    env,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use chrono::{SecondsFormat, Utc};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;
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
    status: String,
    created_at: String,
    updated_at: String,
    last_opened_at: Option<String>,
    notes: Option<String>,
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
    text: String,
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
    text: String,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
struct VideoDetail {
    video: VideoRecord,
    transcript: Option<TranscriptRecord>,
    translations: Vec<TranslationRecord>,
}

const DEFAULT_BASE_URL: &str = "https://stanai2.openai.azure.com/openai/v1/";
const DEFAULT_MODEL: &str = "gpt-5-mini";
const DEFAULT_TARGET_LANGUAGE: &str = "zh-CN";
const TRANSLATION_CHUNK_LIMIT: usize = 2_000;
const TRANSLATION_REQUEST_TIMEOUT_SECS: u64 = 120;
const TRANSLATION_MAX_ATTEMPTS: usize = 2;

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

struct AppState {
    videos: Arc<Mutex<Vec<VideoRecord>>>,
    transcripts: Arc<Mutex<HashMap<String, TranscriptRecord>>>,
    translations: Arc<Mutex<HashMap<String, Vec<TranslationRecord>>>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            videos: Arc::new(Mutex::new(Vec::new())),
            transcripts: Arc::new(Mutex::new(HashMap::new())),
            translations: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

fn timestamp_now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn load_translation_config() -> Result<TranslationConfig, String> {
    let api_key = env::var("AZURE_OPENAI_API_KEY")
        .map_err(|_| "Missing AZURE_OPENAI_API_KEY environment variable.".to_string())?;
    let base_url = env::var("AZURE_OPENAI_BASE_URL")
        .or_else(|_| env::var("OPENAI_BASE_URL"))
        .unwrap_or_else(|_| DEFAULT_BASE_URL.to_string());
    let model = env::var("AZURE_OPENAI_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.to_string());

    Ok(TranslationConfig {
        base_url,
        api_key,
        model,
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

fn import_storage_dir(video_id: &str) -> PathBuf {
    std::env::temp_dir().join("youclip-imports").join(video_id)
}

fn run_yt_dlp(args: &[String]) -> Result<Vec<u8>, String> {
    let output = Command::new("yt-dlp")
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
                return Err(last_error.unwrap_or_else(|| "Azure OpenAI request failed.".to_string()));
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
    let name = path.file_name().and_then(|value| value.to_str()).unwrap_or_default();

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
    let file_name = path.file_name().and_then(|value| value.to_str()).unwrap_or_default();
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

        let plain = decode_html_entities(&strip_html_tags(trimmed));
        let normalized = plain.split_whitespace().collect::<Vec<_>>().join(" ");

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
    local_video_id: &str,
    youtube_video_id: &str,
    url: &str,
    metadata: &YtDlpMetadata,
    created_at: &str,
    updated_at: &str,
) -> Result<(TranscriptRecord, Option<String>), String> {
    let storage_dir = import_storage_dir(local_video_id);
    fs::create_dir_all(&storage_dir)
        .map_err(|error| format!("Failed to prepare import directory: {error}"))?;

    let output_template = storage_dir.join("%(id)s.%(ext)s");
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

    let output = Command::new("yt-dlp")
        .args(&args)
        .output()
        .map_err(|error| format!("Failed to launch yt-dlp: {error}"))?;

    let subtitle_files = fs::read_dir(&storage_dir)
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
    let clean_text = clean_vtt(&raw_content);

    if clean_text.trim().is_empty() {
        return Err("Subtitle file was downloaded, but no readable transcript text could be extracted.".to_string());
    }

    let clean_path = storage_dir.join(format!("{youtube_video_id}.clean.txt"));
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
        Some(yt_dlp_error_detail(&output.stdout, &output.stderr, output.status))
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
            text: clean_text,
            created_at: created_at.to_string(),
            updated_at: updated_at.to_string(),
        },
        warning,
    ))
}

fn failure_transcript(video_id: &str, created_at: &str, updated_at: &str, error: String) -> TranscriptRecord {
    TranscriptRecord {
        id: format!("transcript-{video_id}"),
        video_id: video_id.to_string(),
        source_type: "auto_subtitle".to_string(),
        source_language: "unknown".to_string(),
        raw_vtt_path: None,
        clean_text_path: None,
        fetch_status: "failed".to_string(),
        fetch_error: Some(error.clone()),
        text: format!("Transcript import failed.\n\n{error}"),
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
    }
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
        status: status.to_string(),
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
        last_opened_at: Some(updated_at.to_string()),
        notes,
    }
}

fn pending_transcript(video_id: &str, created_at: &str, updated_at: &str) -> TranscriptRecord {
    TranscriptRecord {
        id: format!("transcript-{video_id}"),
        video_id: video_id.to_string(),
        source_type: "auto_subtitle".to_string(),
        source_language: "unknown".to_string(),
        raw_vtt_path: None,
        clean_text_path: None,
        fetch_status: "pending".to_string(),
        fetch_error: None,
        text: String::new(),
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
    }
}

fn failed_translation(
    video_id: &str,
    transcript_id: &str,
    created_at: &str,
    updated_at: &str,
    error: String,
) -> TranslationRecord {
    TranslationRecord {
        id: format!("translation-{video_id}"),
        video_id: video_id.to_string(),
        transcript_id: transcript_id.to_string(),
        target_language: DEFAULT_TARGET_LANGUAGE.to_string(),
        model_name: DEFAULT_MODEL.to_string(),
        prompt_profile: "default".to_string(),
        status: "failed".to_string(),
        output_text_path: None,
        partial_output_text_path: None,
        error_message: Some(error.clone()),
        text: format!("Translation failed.\n\n{error}"),
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
    }
}

fn running_translation(
    video_id: &str,
    transcript_id: &str,
    model_name: &str,
    created_at: &str,
    updated_at: &str,
) -> TranslationRecord {
    TranslationRecord {
        id: format!("translation-{video_id}"),
        video_id: video_id.to_string(),
        transcript_id: transcript_id.to_string(),
        target_language: DEFAULT_TARGET_LANGUAGE.to_string(),
        model_name: model_name.to_string(),
        prompt_profile: "default".to_string(),
        status: "running".to_string(),
        output_text_path: None,
        partial_output_text_path: None,
        error_message: None,
        text: String::new(),
        created_at: created_at.to_string(),
        updated_at: updated_at.to_string(),
    }
}

fn update_video_status(
    videos: &Arc<Mutex<Vec<VideoRecord>>>,
    video_id: &str,
    status: &str,
    notes: Option<String>,
) {
    if let Ok(mut stored_videos) = videos.lock() {
        if let Some(video) = stored_videos.iter_mut().find(|candidate| candidate.id == video_id) {
            video.status = status.to_string();
            video.updated_at = timestamp_now();
            video.last_opened_at = Some(video.updated_at.clone());
            video.notes = notes;
        }
    }
}

fn upsert_translation_record(
    translations: &Arc<Mutex<HashMap<String, Vec<TranslationRecord>>>>,
    video_id: &str,
    translation: TranslationRecord,
) {
    if let Ok(mut stored_translations) = translations.lock() {
        stored_translations.insert(video_id.to_string(), vec![translation]);
    }
}

fn upsert_transcript_record(
    transcripts: &Arc<Mutex<HashMap<String, TranscriptRecord>>>,
    video_id: &str,
    transcript: TranscriptRecord,
) {
    if let Ok(mut stored_transcripts) = transcripts.lock() {
        stored_transcripts.insert(video_id.to_string(), transcript);
    }
}

fn upsert_video_record(videos: &Arc<Mutex<Vec<VideoRecord>>>, video: VideoRecord) {
    if let Ok(mut stored_videos) = videos.lock() {
        if let Some(existing) = stored_videos
            .iter_mut()
            .find(|candidate| candidate.id == video.id)
        {
            *existing = video;
        } else {
            stored_videos.insert(0, video);
        }
    }
}

fn spawn_import_job(
    videos: Arc<Mutex<Vec<VideoRecord>>>,
    transcripts: Arc<Mutex<HashMap<String, TranscriptRecord>>>,
    translations: Arc<Mutex<HashMap<String, Vec<TranslationRecord>>>>,
    local_id: String,
    extracted_video_id: String,
    url: String,
    created_at: String,
) {
    thread::spawn(move || {
        let metadata = match fetch_video_metadata(&url) {
            Ok(metadata) => metadata,
            Err(error) => {
                let updated_at = timestamp_now();
                let video = imported_video_record(
                    &local_id,
                    extracted_video_id.clone(),
                    &url,
                    None,
                    "failed",
                    Some(error.clone()),
                    &created_at,
                    &updated_at,
                );
                upsert_video_record(&videos, video);
                upsert_transcript_record(
                    &transcripts,
                    &local_id,
                    failure_transcript(&local_id, &created_at, &updated_at, error),
                );
                if let Ok(mut stored_translations) = translations.lock() {
                    stored_translations.remove(&local_id);
                }
                return;
            }
        };

        let youtube_video_id = metadata
            .id
            .clone()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| extracted_video_id.clone());

        let metadata_updated_at = timestamp_now();
        let metadata_video = imported_video_record(
            &local_id,
            youtube_video_id.clone(),
            &url,
            Some(&metadata),
            "fetching_transcript",
            Some("Fetching transcript in background.".to_string()),
            &created_at,
            &metadata_updated_at,
        );
        upsert_video_record(&videos, metadata_video);

        match fetch_transcript(
            &local_id,
            &youtube_video_id,
            &url,
            &metadata,
            &created_at,
            &metadata_updated_at,
        ) {
            Ok((transcript, warning)) => {
                let updated_at = timestamp_now();
                upsert_transcript_record(&transcripts, &local_id, transcript.clone());

                let model_name =
                    env::var("AZURE_OPENAI_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.to_string());
                let note = match warning {
                    Some(detail) => format!(
                        "Metadata and transcript imported. Translation running in background. Partial subtitle warning: {detail}"
                    ),
                    None => {
                        "Metadata and transcript imported. Translation running in background."
                            .to_string()
                    }
                };

                let translating_video = imported_video_record(
                    &local_id,
                    youtube_video_id,
                    &url,
                    Some(&metadata),
                    "translating",
                    Some(note.clone()),
                    &created_at,
                    &updated_at,
                );
                upsert_video_record(&videos, translating_video);
                upsert_translation_record(
                    &translations,
                    &local_id,
                    running_translation(
                        &local_id,
                        &transcript.id,
                        &model_name,
                        &created_at,
                        &updated_at,
                    ),
                );
                spawn_translation_job(videos, translations, local_id, transcript, note);
            }
            Err(error) => {
                let updated_at = timestamp_now();
                upsert_transcript_record(
                    &transcripts,
                    &local_id,
                    failure_transcript(&local_id, &created_at, &updated_at, error.clone()),
                );
                if let Ok(mut stored_translations) = translations.lock() {
                    stored_translations.remove(&local_id);
                }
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
                upsert_video_record(&videos, failed_video);
            }
        }
    });
}

fn spawn_translation_job(
    videos: Arc<Mutex<Vec<VideoRecord>>>,
    translations: Arc<Mutex<HashMap<String, Vec<TranslationRecord>>>>,
    video_id: String,
    transcript: TranscriptRecord,
    initial_note: String,
) {
    thread::spawn(move || {
        let config = match load_translation_config() {
            Ok(value) => value,
            Err(error) => {
                let failed = failed_translation(
                    &video_id,
                    &transcript.id,
                    &transcript.created_at,
                    &timestamp_now(),
                    error.clone(),
                );
                upsert_translation_record(&translations, &video_id, failed);
                update_video_status(&videos, &video_id, "failed", Some(error));
                return;
            }
        };

        let chunks = split_text_for_translation(&transcript.text, TRANSLATION_CHUNK_LIMIT);
        if chunks.is_empty() {
            let error = "Transcript is empty; nothing to translate.".to_string();
            let failed = failed_translation(
                &video_id,
                &transcript.id,
                &transcript.created_at,
                &timestamp_now(),
                error.clone(),
            );
            upsert_translation_record(&translations, &video_id, failed);
            update_video_status(&videos, &video_id, "failed", Some(error));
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
                    &video_id,
                    &transcript.id,
                    &transcript.created_at,
                    &timestamp_now(),
                    message.clone(),
                );
                upsert_translation_record(&translations, &video_id, failed);
                update_video_status(&videos, &video_id, "failed", Some(message));
                return;
            }
        };

        let mut translated_chunks = Vec::with_capacity(chunks.len());
        for (index, chunk) in chunks.iter().enumerate() {
            match translate_chunk(&client, &config, chunk, index, chunks.len()) {
                Ok(text) => {
                    translated_chunks.push(text);
                    let mut partial = running_translation(
                        &video_id,
                        &transcript.id,
                        &config.model,
                        &transcript.created_at,
                        &timestamp_now(),
                    );
                    partial.text = translated_chunks.join("\n\n");
                    upsert_translation_record(&translations, &video_id, partial);
                }
                Err(error) => {
                    let mut failed = failed_translation(
                        &video_id,
                        &transcript.id,
                        &transcript.created_at,
                        &timestamp_now(),
                        error.clone(),
                    );
                    failed.text = if translated_chunks.is_empty() {
                        failed.text
                    } else {
                        format!("{}\n\nTranslation failed after partial output.\n\n{}", translated_chunks.join("\n\n"), error)
                    };
                    upsert_translation_record(&translations, &video_id, failed);
                    update_video_status(
                        &videos,
                        &video_id,
                        "failed",
                        Some(format!("Transcript imported, but translation failed: {error}")),
                    );
                    return;
                }
            }
        }

        let mut completed = running_translation(
            &video_id,
            &transcript.id,
            &config.model,
            &transcript.created_at,
            &timestamp_now(),
        );
        completed.status = "completed".to_string();
        completed.text = translated_chunks.join("\n\n");
        upsert_translation_record(&translations, &video_id, completed);
        update_video_status(&videos, &video_id, "completed", Some(initial_note));
    });
}

#[tauri::command]
fn list_videos(state: State<'_, AppState>) -> Result<Vec<VideoRecord>, String> {
    let videos = state.videos.lock().map_err(|error| error.to_string())?;
    Ok(videos.clone())
}

#[tauri::command]
fn get_video_detail(video_id: String, state: State<'_, AppState>) -> Result<VideoDetail, String> {
    let video = {
        let videos = state.videos.lock().map_err(|error| error.to_string())?;
        videos
            .iter()
            .find(|candidate| candidate.id == video_id)
            .cloned()
            .ok_or_else(|| "Video not found".to_string())?
    };

    let transcript = {
        let transcripts = state
            .transcripts
            .lock()
            .map_err(|error| error.to_string())?;
        transcripts.get(&video.id).cloned()
    };

    let translations = {
        let translations = state
            .translations
            .lock()
            .map_err(|error| error.to_string())?;
        translations.get(&video.id).cloned().unwrap_or_default()
    };

    Ok(VideoDetail {
        video,
        transcript,
        translations,
    })
}

#[tauri::command]
fn import_video(url: String, state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let trimmed_url = url.trim();
    if trimmed_url.is_empty() {
        return Err("Please paste a YouTube URL.".to_string());
    }

    let extracted_video_id = extract_youtube_video_id(trimmed_url).ok_or_else(|| {
        "Unsupported YouTube URL. Please use a standard watch, short, or youtu.be link."
            .to_string()
    })?;

    let created_at = timestamp_now();
    let local_id = Uuid::new_v4().to_string();
    let videos_state = Arc::clone(&state.videos);
    let transcripts_state = Arc::clone(&state.transcripts);
    let translations_state = Arc::clone(&state.translations);
    let initial_video = imported_video_record(
        &local_id,
        extracted_video_id.clone(),
        trimmed_url,
        None,
        "pending",
        Some("Import queued. Fetching metadata and transcript in background.".to_string()),
        &created_at,
        &created_at,
    );
    let initial_transcript = pending_transcript(&local_id, &created_at, &created_at);

    {
        let mut videos = state.videos.lock().map_err(|error| error.to_string())?;
        videos.insert(0, initial_video.clone());
    }

    {
        let mut stored_transcripts = transcripts_state
            .lock()
            .map_err(|error| error.to_string())?;
        stored_transcripts.insert(initial_video.id.clone(), initial_transcript);
    }

    spawn_import_job(
        videos_state,
        transcripts_state,
        translations_state,
        local_id,
        extracted_video_id,
        trimmed_url.to_string(),
        created_at,
    );

    Ok(serde_json::json!({ "video": initial_video }))
}

pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            list_videos,
            get_video_detail,
            import_video
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::{clean_vtt, extract_youtube_video_id, split_text_for_translation};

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
    fn cleans_basic_vtt_payload() {
        let input = "WEBVTT\n\n1\n00:00:00.000 --> 00:00:02.000\n<v Roger>Hello &amp; welcome</v>\n\n2\n00:00:02.000 --> 00:00:04.000\nHello &amp; welcome\n<00:00:04.000><c>to YouClip</c>";
        let expected = "Hello & welcome\nto YouClip";

        assert_eq!(clean_vtt(input), expected);
    }

    #[test]
    fn splits_long_text_for_translation() {
        let input = "alpha beta gamma\n\ndelta epsilon zeta\n\neta theta iota";
        let chunks = split_text_for_translation(input, 18);

        assert_eq!(chunks, vec!["alpha beta gamma", "delta epsilon zeta", "eta theta iota"]);
    }
}
