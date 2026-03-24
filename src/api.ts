import type { AppSettings, ImportVideoResponse, NoteRecord, VideoDetail, VideoRecord } from "./types";

async function invokeIfAvailable<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error("Tauri runtime unavailable");
  }

  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

export async function listVideos(): Promise<VideoRecord[]> {
  if (!("__TAURI_INTERNALS__" in window)) {
    return [];
  }

  return invokeIfAvailable<VideoRecord[]>("list_videos");
}

export async function getVideoDetail(videoId: string): Promise<VideoDetail> {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error(`Video detail unavailable outside Tauri for ${videoId}.`);
  }

  return invokeIfAvailable<VideoDetail>("get_video_detail", { videoId });
}

export async function updateVideoPlaybackPosition(
  videoId: string,
  playbackPositionSeconds: number
): Promise<VideoRecord> {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error("Tauri runtime unavailable");
  }

  return invokeIfAvailable<VideoRecord>("update_video_playback_position", {
    videoId,
    playbackPositionSeconds
  });
}

export async function trashVideo(videoId: string): Promise<VideoRecord> {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error("Tauri runtime unavailable");
  }

  return invokeIfAvailable<VideoRecord>("trash_video", { videoId });
}

export async function restoreVideo(videoId: string): Promise<VideoRecord> {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error("Tauri runtime unavailable");
  }

  return invokeIfAvailable<VideoRecord>("restore_video", { videoId });
}

export async function markVideoDone(videoId: string): Promise<VideoRecord> {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error("Tauri runtime unavailable");
  }

  return invokeIfAvailable<VideoRecord>("mark_video_done", { videoId });
}

export async function markVideoNew(videoId: string): Promise<VideoRecord> {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error("Tauri runtime unavailable");
  }

  return invokeIfAvailable<VideoRecord>("mark_video_new", { videoId });
}

export async function openUrlInBrowser(url: string): Promise<void> {
  if (!("__TAURI_INTERNALS__" in window)) {
    window.open(url, "_blank", "noopener,noreferrer");
    return;
  }

  return invokeIfAvailable<void>("open_url_in_browser", { url });
}

export async function importVideo(url: string, autoTranslate: boolean): Promise<ImportVideoResponse> {
  if (!("__TAURI_INTERNALS__" in window)) {
    const now = new Date().toISOString();
    return {
      video: {
        id: `local-${Date.now()}`,
        youtube_url: url,
        youtube_video_id: null,
        title: "Browser preview only",
        channel_name: "Tauri runtime unavailable",
        thumbnail_url: null,
        duration_seconds: null,
        playback_position_seconds: 0,
        status: "failed",
        created_at: now,
        updated_at: now,
        last_opened_at: now,
        library_state: "new",
        deleted_at: null,
        notes: "Run the desktop app to import with yt-dlp."
      }
    };
  }

  return invokeIfAvailable<ImportVideoResponse>("import_video", { url, autoTranslate });
}

export async function startTranslation(videoId: string): Promise<void> {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error("Tauri runtime unavailable");
  }

  return invokeIfAvailable<void>("start_translation", { videoId });
}

export async function retryTranscriptFetch(videoId: string): Promise<void> {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error("Tauri runtime unavailable");
  }

  return invokeIfAvailable<void>("retry_transcript_fetch", { videoId });
}

export async function generateSummaries(videoId: string): Promise<void> {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error("Tauri runtime unavailable");
  }

  return invokeIfAvailable<void>("generate_summaries", { videoId });
}

export async function createNote(
  videoId: string,
  timestampSeconds: number,
  content: string
): Promise<NoteRecord> {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error("Tauri runtime unavailable");
  }

  return invokeIfAvailable<NoteRecord>("create_note", { videoId, timestampSeconds, content });
}

export async function deleteNote(noteId: string): Promise<void> {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error("Tauri runtime unavailable");
  }

  return invokeIfAvailable<void>("delete_note", { noteId });
}

export async function getAppSettings(): Promise<AppSettings> {
  if (!("__TAURI_INTERNALS__" in window)) {
    return {
      llm_profiles: [],
      translation_profile_id: null,
      summary_profile_id: null
    };
  }

  return invokeIfAvailable<AppSettings>("get_app_settings");
}

export async function saveAppSettings(settings: AppSettings): Promise<AppSettings> {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error("Tauri runtime unavailable");
  }

  return invokeIfAvailable<AppSettings>("save_app_settings", { settings });
}
