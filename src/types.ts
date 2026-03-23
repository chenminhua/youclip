export type VideoStatus =
  | "pending"
  | "fetching_transcript"
  | "transcript_ready"
  | "translating"
  | "completed"
  | "failed";

export type VideoLibraryState = "new" | "done" | "deleted";

export interface VideoRecord {
  id: string;
  youtube_url: string;
  youtube_video_id: string | null;
  title: string;
  channel_name: string;
  thumbnail_url: string | null;
  duration_seconds: number | null;
  playback_position_seconds: number;
  status: VideoStatus;
  created_at: string;
  updated_at: string;
  last_opened_at: string | null;
  library_state: VideoLibraryState;
  deleted_at: string | null;
  notes: string | null;
}

export interface TranscriptRecord {
  id: string;
  video_id: string;
  source_type: "subtitle" | "auto_subtitle" | "manual_import";
  source_language: string;
  raw_vtt_path: string | null;
  clean_text_path: string | null;
  fetch_status: "pending" | "running" | "completed" | "failed";
  fetch_error: string | null;
  progress: ProgressState | null;
  word_count: number | null;
  duration_ms: number | null;
  text: string;
  timed_segments: TimedTextSegment[];
  created_at: string;
  updated_at: string;
}

export interface TranslationRecord {
  id: string;
  video_id: string;
  transcript_id: string;
  target_language: string;
  model_name: string;
  prompt_profile: string;
  status: "pending" | "running" | "completed" | "failed";
  output_text_path: string | null;
  partial_output_text_path: string | null;
  error_message: string | null;
  progress: ProgressState | null;
  word_count: number | null;
  duration_ms: number | null;
  text: string;
  created_at: string;
  updated_at: string;
}

export interface SummaryRecord {
  id: string;
  video_id: string;
  source_kind: "transcript" | "translation";
  source_record_id: string;
  source_language: string;
  status: "pending" | "running" | "completed" | "failed";
  output_text_path: string | null;
  error_message: string | null;
  text: string;
  created_at: string;
  updated_at: string;
}

export interface NoteRecord {
  id: string;
  video_id: string;
  timestamp_seconds: number;
  content: string;
  created_at: string;
  updated_at: string;
}

export interface LlmProfile {
  id: string;
  name: string;
  base_url: string;
  api_key: string;
  model: string;
}

export interface AppSettings {
  llm_profiles: LlmProfile[];
  translation_profile_id: string | null;
  summary_profile_id: string | null;
}

export interface VideoDetail {
  video: VideoRecord;
  transcript: TranscriptRecord | null;
  translations: TranslationRecord[];
  summaries: SummaryRecord[];
  notes: NoteRecord[];
}

export interface ImportVideoResponse {
  video: VideoRecord;
}

export interface TimedTextSegment {
  start_seconds: number;
  end_seconds: number;
  text: string;
}

export interface ProgressState {
  current: number;
  total: number;
  label: string;
}
