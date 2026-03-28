import { FormEvent, PointerEvent as ReactPointerEvent, ReactNode, useEffect, useRef, useState } from "react";
import {
  createNote,
  deleteNote,
  generateSummaries,
  getAppSettings,
  getVideoDetail,
  importVideo,
  listVideos,
  markVideoDone,
  markVideoNew,
  openUrlInBrowser,
  restoreVideo,
  retryTranscriptFetch,
  saveAppSettings,
  startTranslation,
  trashVideo,
  updateVideoPlaybackPosition
} from "./api";
import type {
  AppSettings,
  LlmProfile,
  NoteRecord,
  ProgressState,
  SummaryRecord,
  TimedTextSegment,
  TranscriptRecord,
  TranslationRecord,
  VideoDetail,
  VideoLibraryState,
  VideoRecord
} from "./types";

type LibraryFilter = "all" | "new" | "deleted";
type AppScreen = "library" | "settings";
type ReadingTab = "transcript" | "translation" | "summary" | "notes";

interface TranslationProgressEvent {
  video_id: string;
  translation: TranslationRecord;
}

interface TranscriptProgressEvent {
  video_id: string;
  transcript: TranscriptRecord;
}

interface VideoProgressEvent {
  video: VideoRecord;
}

interface SummaryProgressEvent {
  video_id: string;
  summary: SummaryRecord;
}

interface ProgressHeaderProps {
  title: string;
  progress: ProgressState | null | undefined;
  status: "pending" | "running" | "completed" | "failed";
  wordCount?: number | null;
  durationMs?: number | null;
  error?: string | null;
}

function LibraryActionIcon({ action }: { action: "delete" | "done" | "restore" | "undo" }) {
  if (action === "delete") {
    return (
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path
          d="M9 3.75h6l.75 1.5H19.5a.75.75 0 0 1 0 1.5H4.5a.75.75 0 0 1 0-1.5h3.75L9 3.75Zm-1.5 6a.75.75 0 0 1 .75-.75h7.5a.75.75 0 0 1 .75.75v7.5a2.25 2.25 0 0 1-2.25 2.25h-4.5A2.25 2.25 0 0 1 7.5 17.25v-7.5Zm3 1.5a.75.75 0 0 0-1.5 0v5.25a.75.75 0 0 0 1.5 0v-5.25Zm4.5 0a.75.75 0 0 0-1.5 0v5.25a.75.75 0 0 0 1.5 0v-5.25Z"
          fill="currentColor"
        />
      </svg>
    );
  }

  if (action === "done") {
    return (
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path
          d="M12 3.75a8.25 8.25 0 1 0 8.25 8.25.75.75 0 0 0-1.5 0A6.75 6.75 0 1 1 12 5.25a.75.75 0 0 0 0-1.5Zm7.28 2.47a.75.75 0 0 1 0 1.06l-7.5 7.5a.75.75 0 0 1-1.06 0l-3-3a.75.75 0 1 1 1.06-1.06l2.47 2.47 6.97-6.97a.75.75 0 0 1 1.06 0Z"
          fill="currentColor"
        />
      </svg>
    );
  }

  if (action === "restore") {
    return (
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path
          d="M12 4.5a7.5 7.5 0 1 1-7.18 9.75.75.75 0 1 1 1.43-.46A6 6 0 1 0 7.93 7.3h3.32a.75.75 0 0 1 0 1.5H4.5V2.25a.75.75 0 0 1 1.5 0v3.62A7.47 7.47 0 0 1 12 4.5Z"
          fill="currentColor"
        />
      </svg>
    );
  }

  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path
        d="M12 4.5a7.47 7.47 0 0 1 6.16 3.22V4.5a.75.75 0 0 1 1.5 0v6.75h-6.75a.75.75 0 0 1 0-1.5h3.32a6 6 0 1 0 1.52 5.95.75.75 0 0 1 1.46.35A7.5 7.5 0 1 1 12 4.5Z"
        fill="currentColor"
      />
    </svg>
  );
}

function ProgressHeader({ title, progress, status, wordCount, durationMs, error }: ProgressHeaderProps) {
  if (status === "completed") {
    return <CompletionMeta title={title} wordCount={wordCount} durationMs={durationMs} />;
  }

  const value = formatProgressValue(progress);
  const isActive = status === "pending" || status === "running";

  return (
    <div className="progress-block" aria-live={isActive ? "polite" : undefined}>
      <div className="progress-copy">
        <span className="eyebrow">{title}</span>
        <strong>{progress?.label ?? title}</strong>
      </div>
      {value ? (
        <>
          <div className="progress-meta">
            <span>{value.percentage}%</span>
            <span>{value.fraction}</span>
          </div>
          <div className="progress-track" aria-hidden="true">
            <div className="progress-fill" style={{ width: `${value.percentage}%` }} />
          </div>
        </>
      ) : null}
      {error ? <p className="error-text progress-error">{error}</p> : null}
    </div>
  );
}

function CompletionMeta({
  title,
  wordCount,
  durationMs
}: {
  title: string;
  wordCount?: number | null;
  durationMs?: number | null;
}) {
  const summary = formatCompletionSummary(wordCount, durationMs);
  if (!summary) {
    return null;
  }

  return (
    <div className="completion-meta">
      <span className="eyebrow">{title}</span>
      <span>{summary}</span>
    </div>
  );
}

function getErrorMessage(error: unknown): string {
  if (typeof error === "string") {
    return error;
  }

  if (error instanceof Error) {
    return error.message;
  }

  return "Unknown error";
}

function createEmptyProfile(index: number): LlmProfile {
  return {
    id:
      typeof crypto !== "undefined" && "randomUUID" in crypto
        ? crypto.randomUUID()
        : `llm-${Date.now()}-${index}`,
    name: `LLM ${index + 1}`,
    base_url: "",
    api_key: "",
    model: ""
  };
}

function mergeVideoRecord(records: VideoRecord[], incoming: VideoRecord): VideoRecord[] {
  const nextRecords = [...records];
  const existingIndex = nextRecords.findIndex((record) => record.id === incoming.id);

  if (existingIndex >= 0) {
    nextRecords[existingIndex] = incoming;
  } else {
    nextRecords.push(incoming);
  }

  nextRecords.sort((left, right) => Date.parse(right.updated_at) - Date.parse(left.updated_at));
  return nextRecords;
}

function formatDuration(durationSeconds: number | null): string {
  if (!durationSeconds) {
    return "Unknown length";
  }

  const minutes = Math.floor(durationSeconds / 60);
  const seconds = durationSeconds % 60;
  return `${minutes}:${seconds.toString().padStart(2, "0")}`;
}

function formatTimestamp(seconds: number): string {
  const normalized = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(normalized / 3600);
  const minutes = Math.floor((normalized % 3600) / 60);
  const remainingSeconds = normalized % 60;

  if (hours > 0) {
    return `${hours}:${minutes.toString().padStart(2, "0")}:${remainingSeconds.toString().padStart(2, "0")}`;
  }

  return `${minutes}:${remainingSeconds.toString().padStart(2, "0")}`;
}

function sortNotesByTimestamp(notes: NoteRecord[]): NoteRecord[] {
  return [...notes].sort((left, right) => {
    if (left.timestamp_seconds !== right.timestamp_seconds) {
      return left.timestamp_seconds - right.timestamp_seconds;
    }

    return Date.parse(left.created_at) - Date.parse(right.created_at);
  });
}

function formatProgressValue(progress: ProgressState | null | undefined): {
  ratio: number;
  percentage: number;
  fraction: string;
} | null {
  if (!progress || progress.total <= 0) {
    return null;
  }

  const current = Math.max(0, Math.min(progress.current, progress.total));
  const ratio = current / progress.total;
  return {
    ratio,
    percentage: Math.round(ratio * 100),
    fraction: `${current}/${progress.total}`
  };
}

function formatDurationMs(durationMs: number | null | undefined): string | null {
  if (durationMs === null || durationMs === undefined || durationMs < 0) {
    return null;
  }

  if (durationMs < 1000) {
    return `${durationMs}ms`;
  }

  const seconds = durationMs / 1000;
  return seconds >= 10 ? `${seconds.toFixed(0)}s` : `${seconds.toFixed(1)}s`;
}

function formatCompletionSummary(
  wordCount: number | null | undefined,
  durationMs: number | null | undefined
): string | null {
  const parts: string[] = [];
  if (typeof wordCount === "number") {
    parts.push(`${wordCount} words`);
  }

  const durationLabel = formatDurationMs(durationMs);
  if (durationLabel) {
    parts.push(`in ${durationLabel}`);
  }

  return parts.length ? parts.join(" ") : null;
}

function getEmbedUrl(video: VideoRecord | null | undefined): string | null {
  if (!video?.youtube_video_id) {
    return null;
  }

  const params = new URLSearchParams({
    rel: "0",
    enablejsapi: "1",
    playsinline: "1"
  });

  if (supportsEmbeddedYoutubePlayback()) {
    params.set("origin", window.location.origin);
  }

  const startAt = Math.max(0, Math.floor(video.playback_position_seconds));
  if (startAt > 0) {
    params.set("start", startAt.toString());
  }

  return `https://www.youtube-nocookie.com/embed/${video.youtube_video_id}?${params.toString()}`;
}

function supportsEmbeddedYoutubePlayback(): boolean {
  const { protocol, hostname } = window.location;
  if (protocol !== "http:" && protocol !== "https:") {
    return false;
  }

  return hostname !== "tauri.localhost";
}

interface VideoPlayerProps {
  video: VideoRecord;
  seekToSeconds: number | null;
  onPlaybackPositionChange: (video: VideoRecord) => void;
  onPlaybackObservedChange: (seconds: number) => void;
  onError: (message: string) => void;
}

function VideoPlayer({
  video,
  seekToSeconds,
  onPlaybackPositionChange,
  onPlaybackObservedChange,
  onError
}: VideoPlayerProps) {
  const canEmbed = supportsEmbeddedYoutubePlayback();
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const latestVideoRef = useRef(video);
  const latestSavedPositionRef = useRef(video.playback_position_seconds);
  const latestObservedPositionRef = useRef(video.playback_position_seconds);
  const onPlaybackPositionChangeRef = useRef(onPlaybackPositionChange);
  const onPlaybackObservedChangeRef = useRef(onPlaybackObservedChange);
  const onErrorRef = useRef(onError);
  const saveInFlightRef = useRef(false);
  const lastReportedSecondRef = useRef(Math.floor(video.playback_position_seconds));
  const pollTickRef = useRef(0);
  const [playerSrc, setPlayerSrc] = useState(() => getEmbedUrl(video) ?? "");

  latestVideoRef.current = video;
  onPlaybackPositionChangeRef.current = onPlaybackPositionChange;
  onPlaybackObservedChangeRef.current = onPlaybackObservedChange;
  onErrorRef.current = onError;

  useEffect(() => {
    latestSavedPositionRef.current = video.playback_position_seconds;
    latestObservedPositionRef.current = video.playback_position_seconds;
    lastReportedSecondRef.current = Math.floor(video.playback_position_seconds);
    pollTickRef.current = 0;
  }, [video.id, video.playback_position_seconds]);

  useEffect(() => {
    setPlayerSrc(getEmbedUrl(video) ?? "");
  }, [video.id]);

  useEffect(() => {
    if (!canEmbed) {
      return;
    }

    const iframe = iframeRef.current;
    if (!iframe || !video.youtube_video_id) {
      return;
    }

    const postToPlayer = (payload: Record<string, unknown>) => {
      iframe.contentWindow?.postMessage(JSON.stringify(payload), "https://www.youtube.com");
      iframe.contentWindow?.postMessage(JSON.stringify(payload), "https://www.youtube-nocookie.com");
    };

    const saveProgress = async (nextSeconds?: number) => {
      if (saveInFlightRef.current) {
        return;
      }

      const activeVideo = latestVideoRef.current;
      const currentSeconds = nextSeconds ?? latestObservedPositionRef.current ?? activeVideo.playback_position_seconds ?? 0;
      const normalizedSeconds = Math.max(0, Math.floor(currentSeconds));

      if (normalizedSeconds === latestSavedPositionRef.current) {
        return;
      }

      saveInFlightRef.current = true;

      try {
        const updatedVideo = await updateVideoPlaybackPosition(activeVideo.id, normalizedSeconds);
        latestSavedPositionRef.current = updatedVideo.playback_position_seconds;
        onPlaybackPositionChangeRef.current(updatedVideo);
      } catch (error) {
        onErrorRef.current(getErrorMessage(error));
      } finally {
        saveInFlightRef.current = false;
      }
    };

    let intervalId: number | null = null;

    const startPolling = () => {
      if (intervalId !== null) {
        window.clearInterval(intervalId);
      }

      intervalId = window.setInterval(() => {
        postToPlayer({ event: "command", func: "getCurrentTime", args: [] });
        pollTickRef.current += 1;
        if (pollTickRef.current % 5 === 0) {
          void saveProgress();
        }
      }, 1000);
    };

    const stopPolling = () => {
      if (intervalId !== null) {
        window.clearInterval(intervalId);
        intervalId = null;
      }
    };

    const handleMessage = (event: MessageEvent) => {
      if (event.source !== iframe.contentWindow) {
        return;
      }

      if (typeof event.origin !== "string" || !/^https:\/\/www\.youtube(-nocookie)?\.com$/.test(event.origin)) {
        return;
      }

      let payload: unknown = event.data;
      if (typeof payload === "string") {
        try {
          payload = JSON.parse(payload);
        } catch {
          return;
        }
      }

      if (!payload || typeof payload !== "object") {
        return;
      }

      const message = payload as {
        event?: string;
        info?: number | { currentTime?: number; playerState?: number };
      };

      if (message.event === "onReady") {
        postToPlayer({ event: "command", func: "addEventListener", args: ["onStateChange"] });
        postToPlayer({ event: "command", func: "getCurrentTime", args: [] });
        return;
      }

      if (message.event === "onStateChange" && typeof message.info === "number") {
        if (message.info === 1) {
          startPolling();
        } else if (message.info === 2) {
          stopPolling();
          postToPlayer({ event: "command", func: "getCurrentTime", args: [] });
          void saveProgress();
        } else if (message.info === 0) {
          stopPolling();
          latestObservedPositionRef.current = 0;
          void saveProgress(0);
        }
        return;
      }

      if (message.event === "infoDelivery" && message.info && typeof message.info === "object") {
        const currentTime = message.info.currentTime;
        if (typeof currentTime === "number" && Number.isFinite(currentTime)) {
          latestObservedPositionRef.current = currentTime;
          const currentSecond = Math.max(0, Math.floor(currentTime));
          if (currentSecond !== lastReportedSecondRef.current) {
            lastReportedSecondRef.current = currentSecond;
            onPlaybackObservedChangeRef.current(currentSecond);
          }
        }
      }
    };

    const handleLoad = () => {
      postToPlayer({ event: "listening", id: video.id, channel: "widget" });
      postToPlayer({ event: "command", func: "addEventListener", args: ["onReady"] });
      postToPlayer({ event: "command", func: "addEventListener", args: ["onStateChange"] });
      postToPlayer({ event: "command", func: "getCurrentTime", args: [] });
    };

    const handleBeforeUnload = () => {
      void saveProgress();
    };

    iframe.addEventListener("load", handleLoad);
    window.addEventListener("message", handleMessage);
    window.addEventListener("beforeunload", handleBeforeUnload);

    return () => {
      stopPolling();
      iframe.removeEventListener("load", handleLoad);
      window.removeEventListener("message", handleMessage);
      window.removeEventListener("beforeunload", handleBeforeUnload);
      void saveProgress(latestObservedPositionRef.current);
    };
  }, [canEmbed, video.id, video.youtube_video_id]);

  useEffect(() => {
    if (!canEmbed || seekToSeconds === null) {
      return;
    }

    const iframe = iframeRef.current;
    if (!iframe) {
      return;
    }

    const normalizedSeconds = Math.max(0, Math.floor(seekToSeconds));
    latestObservedPositionRef.current = normalizedSeconds;
    lastReportedSecondRef.current = normalizedSeconds;
    onPlaybackObservedChangeRef.current(normalizedSeconds);

    const payload = JSON.stringify({
      event: "command",
      func: "seekTo",
      args: [normalizedSeconds, true]
    });
    iframe.contentWindow?.postMessage(payload, "https://www.youtube.com");
    iframe.contentWindow?.postMessage(payload, "https://www.youtube-nocookie.com");
  }, [canEmbed, seekToSeconds]);

  if (!canEmbed) {
    return (
      <div className="video-empty-state video-player-fallback">
        <span className="eyebrow">Video Player</span>
        <h2>{video.title || "Watch on YouTube"}</h2>
        <p>
          The packaged macOS app runs inside a Tauri WebView, and YouTube rejects that embedded
          player request with error 153. Open the video in your browser to watch it reliably.
        </p>
        <div className="video-player-fallback-actions">
          <button
            className="secondary-button"
            type="button"
            onClick={() => void openUrlInBrowser(video.youtube_url).catch((error) => onError(getErrorMessage(error)))}
          >
            Open on YouTube
          </button>
        </div>
      </div>
    );
  }

  return (
    <iframe
      ref={iframeRef}
      className="video-embed"
      src={playerSrc || undefined}
      title={video.title || "YouTube video player"}
      allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; web-share"
      referrerPolicy="strict-origin-when-cross-origin"
      allowFullScreen
    />
  );
}

function isVideoProcessing(
  video: VideoRecord,
  summaryProcessingVideoIds: Set<string>,
  summaryRequestVideoId: string | null
): boolean {
  return (
    video.status === "pending" ||
    video.status === "fetching_transcript" ||
    video.status === "translating" ||
    summaryProcessingVideoIds.has(video.id) ||
    summaryRequestVideoId === video.id
  );
}

function formatTranscriptText(text: string): string {
  return text
    .replace(/\r\n/g, "\n")
    .replace(/\n{3,}/g, "\n\n")
    .replace(/(?<!\n)\n(?!\n)/g, " ")
    .trim();
}

function buildTranscriptParagraphs(text: string): string[] {
  const normalized = formatTranscriptText(text);

  if (!normalized) {
    return [];
  }

  const sentenceChunks = normalized
    .split(/(?<=[.!?。！？])\s+/)
    .map((chunk) => chunk.trim())
    .filter(Boolean);

  if (sentenceChunks.length <= 3) {
    return [normalized];
  }

  const paragraphs: string[] = [];
  let buffer: string[] = [];
  let currentLength = 0;

  for (const sentence of sentenceChunks) {
    buffer.push(sentence);
    currentLength += sentence.length;

    if (buffer.length >= 3 || currentLength >= 280) {
      paragraphs.push(buffer.join(" "));
      buffer = [];
      currentLength = 0;
    }
  }

  if (buffer.length > 0) {
    paragraphs.push(buffer.join(" "));
  }

  return paragraphs;
}

interface SearchMatchRange {
  start: number;
  end: number;
}

function findSearchMatchRanges(text: string, query: string): SearchMatchRange[] {
  const normalizedQuery = query.trim().toLocaleLowerCase();
  if (!normalizedQuery) {
    return [];
  }

  const normalizedText = text.toLocaleLowerCase();
  const matches: SearchMatchRange[] = [];
  let startIndex = 0;

  while (startIndex < normalizedText.length) {
    const matchIndex = normalizedText.indexOf(normalizedQuery, startIndex);
    if (matchIndex < 0) {
      break;
    }

    matches.push({
      start: matchIndex,
      end: matchIndex + normalizedQuery.length
    });
    startIndex = matchIndex + normalizedQuery.length;
  }

  return matches;
}

function countSearchMatches(text: string, query: string): number {
  return findSearchMatchRanges(text, query).length;
}

interface TimedParagraph {
  id: string;
  text: string;
  startSeconds: number | null;
  endSeconds: number | null;
}

function buildTimedParagraphs(segments: TimedTextSegment[], fallbackText: string, prefix: string): TimedParagraph[] {
  if (!segments.length) {
    return buildTranscriptParagraphs(fallbackText).map((text, index) => ({
      id: `${prefix}-${index}`,
      text,
      startSeconds: null,
      endSeconds: null
    }));
  }

  const paragraphs: TimedParagraph[] = [];
  let buffer: TimedTextSegment[] = [];
  let currentLength = 0;

  const flush = () => {
    if (!buffer.length) {
      return;
    }

    paragraphs.push({
      id: `${prefix}-${paragraphs.length}`,
      text: buffer.map((segment) => segment.text).join(" ").trim(),
      startSeconds: buffer[0].start_seconds,
      endSeconds: buffer[buffer.length - 1].end_seconds
    });

    buffer = [];
    currentLength = 0;
  };

  for (const segment of segments) {
    buffer.push(segment);
    currentLength += segment.text.length;

    if (buffer.length >= 3 || currentLength >= 280) {
      flush();
    }
  }

  flush();
  return paragraphs;
}

function findTimedParagraphIndex(paragraphs: TimedParagraph[], playbackSeconds: number): number {
  if (!paragraphs.length) {
    return -1;
  }

  const normalizedSeconds = Math.max(0, Math.floor(playbackSeconds));
  let fallbackIndex = 0;

  for (let index = 0; index < paragraphs.length; index += 1) {
    const paragraph = paragraphs[index];
    if (paragraph.startSeconds === null) {
      continue;
    }

    fallbackIndex = index;
    const paragraphEnd = paragraph.endSeconds ?? paragraph.startSeconds;
    if (normalizedSeconds >= paragraph.startSeconds && normalizedSeconds <= paragraphEnd) {
      return index;
    }

    if (normalizedSeconds < paragraph.startSeconds) {
      return Math.max(0, index - 1);
    }
  }

  return fallbackIndex;
}

function mapTranscriptIndexToTranslationIndex(
  transcriptIndex: number,
  transcriptCount: number,
  translationCount: number
): number {
  if (transcriptIndex < 0 || transcriptCount <= 0 || translationCount <= 0) {
    return -1;
  }

  if (translationCount === 1 || transcriptCount === 1) {
    return 0;
  }

  const ratio = transcriptIndex / (transcriptCount - 1);
  return Math.min(translationCount - 1, Math.max(0, Math.round(ratio * (translationCount - 1))));
}

export default function App() {
  const [activeScreen, setActiveScreen] = useState<AppScreen>("library");
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [videos, setVideos] = useState<VideoRecord[]>([]);
  const [libraryFilter, setLibraryFilter] = useState<LibraryFilter>("all");
  const [selectedVideoId, setSelectedVideoId] = useState<string | null>(null);
  const [detail, setDetail] = useState<VideoDetail | null>(null);
  const [activeTab, setActiveTab] = useState<ReadingTab>("transcript");
  const [settings, setSettings] = useState<AppSettings>({
    llm_profiles: [],
    translation_profile_id: null,
    summary_profile_id: null
  });
  const [settingsLoading, setSettingsLoading] = useState(true);
  const [savingSettings, setSavingSettings] = useState(false);
  const [url, setUrl] = useState("");
  const [isImportModalOpen, setIsImportModalOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [loading, setLoading] = useState(true);
  const [importing, setImporting] = useState(false);
  const [importWithTranslation, setImportWithTranslation] = useState(false);
  const [summaryRequestVideoId, setSummaryRequestVideoId] = useState<string | null>(null);
  const [transcriptRequestVideoId, setTranscriptRequestVideoId] = useState<string | null>(null);
  const [translationRequestVideoId, setTranslationRequestVideoId] = useState<string | null>(null);
  const [summaryStatusesByVideoId, setSummaryStatusesByVideoId] = useState<
    Record<string, Record<string, SummaryRecord["status"]>>
  >({});
  const [error, setError] = useState<string | null>(null);
  const [copiedSectionKey, setCopiedSectionKey] = useState<string | null>(null);
  const [currentPlaybackSeconds, setCurrentPlaybackSeconds] = useState(0);
  const [seekTargetSeconds, setSeekTargetSeconds] = useState<number | null>(null);
  const [noteDraft, setNoteDraft] = useState("");
  const [savingNote, setSavingNote] = useState(false);
  const [deletingNoteId, setDeletingNoteId] = useState<string | null>(null);
  const [videoPaneCollapsed, setVideoPaneCollapsed] = useState(false);
  const [readingPaneCollapsed, setReadingPaneCollapsed] = useState(false);
  const [videoPaneRatio, setVideoPaneRatio] = useState(0.42);
  const [readingSearchOpen, setReadingSearchOpen] = useState(false);
  const [readingSearchQuery, setReadingSearchQuery] = useState("");
  const [readingSearchActiveIndex, setReadingSearchActiveIndex] = useState(0);
  const transcriptParagraphRefs = useRef<Array<HTMLParagraphElement | null>>([]);
  const translationParagraphRefs = useRef<Record<string, Array<HTMLParagraphElement | null>>>({});
  const readingSearchInputRef = useRef<HTMLInputElement | null>(null);
  const readingSearchMatchRefs = useRef<Array<HTMLElement | null>>([]);
  const activeReadingMatchCountRef = useRef(0);
  const detailLayoutRef = useRef<HTMLDivElement | null>(null);
  const selectedVideoIdRef = useRef<string | null>(null);
  const resizeDragStateRef = useRef<{
    pointerId: number;
    boundsTop: number;
    boundsHeight: number;
  } | null>(null);

  useEffect(() => {
    void reloadVideos();
    void reloadSettings();
  }, []);

  useEffect(() => {
    if (!selectedVideoId) {
      return;
    }

    void loadVideoDetail(selectedVideoId);
    setActiveTab("transcript");
  }, [selectedVideoId]);

  useEffect(() => {
    selectedVideoIdRef.current = selectedVideoId;
  }, [selectedVideoId]);

  useEffect(() => {
    setReadingSearchOpen(false);
    setReadingSearchActiveIndex(0);
  }, [selectedVideoId]);

  useEffect(() => {
    setNoteDraft("");
    setSavingNote(false);
    setDeletingNoteId(null);
    setSeekTargetSeconds(null);
  }, [selectedVideoId]);

  useEffect(() => {
    if (!isImportModalOpen) {
      return;
    }

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape" && !importing) {
        closeImportModal();
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [isImportModalOpen, importing]);

  useEffect(() => {
    function handleGlobalKeyDown(event: KeyboardEvent) {
      if (event.metaKey && !event.shiftKey && !event.ctrlKey && !event.altKey && event.key.toLowerCase() === "s") {
        event.preventDefault();
        setSidebarCollapsed((current) => !current);
        return;
      }

      const canOpenReadingSearch =
        activeScreen === "library" &&
        !isImportModalOpen &&
        Boolean(detail) &&
        !readingPaneCollapsed &&
        event.metaKey &&
        !event.shiftKey &&
        !event.ctrlKey &&
        !event.altKey &&
        event.key.toLowerCase() === "f";

      if (canOpenReadingSearch) {
        event.preventDefault();
        setReadingSearchOpen(true);
        return;
      }

      if (
        readingSearchOpen &&
        activeScreen === "library" &&
        !isImportModalOpen &&
        event.metaKey &&
        !event.ctrlKey &&
        !event.altKey &&
        event.key.toLowerCase() === "g"
      ) {
        event.preventDefault();
        const matchCount = activeReadingMatchCountRef.current;
        if (matchCount > 0) {
          setReadingSearchActiveIndex((current) => {
            const nextIndex = current + (event.shiftKey ? -1 : 1);
            return ((nextIndex % matchCount) + matchCount) % matchCount;
          });
        }
        return;
      }

      if (readingSearchOpen && event.key === "Escape") {
        event.preventDefault();
        setReadingSearchOpen(false);
        return;
      }

      if (event.metaKey && !event.shiftKey && !event.ctrlKey && !event.altKey && event.key === ",") {
        event.preventDefault();
        setActiveScreen("settings");
        return;
      }

      if (event.key === "Escape" && activeScreen === "settings" && !savingSettings) {
        setActiveScreen("library");
      }
    }

    window.addEventListener("keydown", handleGlobalKeyDown);
    return () => window.removeEventListener("keydown", handleGlobalKeyDown);
  }, [activeScreen, detail, isImportModalOpen, readingPaneCollapsed, readingSearchOpen, savingSettings]);

  useEffect(() => {
    if (!copiedSectionKey) {
      return;
    }

    const timeoutId = window.setTimeout(() => {
      setCopiedSectionKey((current) => (current === copiedSectionKey ? null : current));
    }, 1800);

    return () => window.clearTimeout(timeoutId);
  }, [copiedSectionKey]);

  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) {
      return;
    }

    const unlistenFns: Array<() => void> = [];

    void (async () => {
      const { listen } = await import("@tauri-apps/api/event");
      const unlistenTranslation = await listen<TranslationProgressEvent>("translation-progress", (event) => {
        const payload = event.payload;

        setDetail((current) => {
          if (!current || current.video.id !== payload.video_id) {
            return current;
          }

          const nextTranslations = [...current.translations];
          const existingIndex = nextTranslations.findIndex(
            (translation) => translation.id === payload.translation.id
          );

          if (existingIndex >= 0) {
            nextTranslations[existingIndex] = payload.translation;
          } else {
            nextTranslations.unshift(payload.translation);
          }

          return {
            ...current,
            translations: nextTranslations
          };
        });
      });

      const unlistenTranscript = await listen<TranscriptProgressEvent>("transcript-progress", (event) => {
        const payload = event.payload;

        setDetail((current) => {
          if (!current || current.video.id !== payload.video_id) {
            return current;
          }

          return {
            ...current,
            transcript: payload.transcript
          };
        });

        // The sidebar card metadata comes from the persisted video record, not the transcript payload.
        // If a background video-progress event is missed, reloading here pulls the updated title/channel
        // from SQLite after yt-dlp metadata has already been written.
        void reloadVideos(payload.video_id);
        if (selectedVideoIdRef.current === payload.video_id) {
          void loadVideoDetail(payload.video_id);
        }
      });

      const unlistenVideo = await listen<VideoProgressEvent>("video-progress", (event) => {
        const payload = event.payload;

        setVideos((current) => mergeVideoRecord(current, payload.video));
        setDetail((current) => {
          if (!current || current.video.id !== payload.video.id) {
            return current;
          }

          return {
            ...current,
            video: payload.video
          };
        });
      });

      const unlistenSummary = await listen<SummaryProgressEvent>("summary-progress", (event) => {
        const payload = event.payload;

        setSummaryStatusesByVideoId((current) => ({
          ...current,
          [payload.video_id]: {
            ...(current[payload.video_id] ?? {}),
            [payload.summary.id]: payload.summary.status
          }
        }));

        setDetail((current) => {
          if (!current || current.video.id !== payload.video_id) {
            return current;
          }

          const nextSummaries = [...current.summaries];
          const existingIndex = nextSummaries.findIndex((summary) => summary.id === payload.summary.id);

          if (existingIndex >= 0) {
            nextSummaries[existingIndex] = payload.summary;
          } else {
            nextSummaries.unshift(payload.summary);
          }

          nextSummaries.sort((left, right) => {
            if (left.source_kind !== right.source_kind) {
              return left.source_kind === "transcript" ? -1 : 1;
            }

            return Date.parse(right.updated_at) - Date.parse(left.updated_at);
          });

          return {
            ...current,
            summaries: nextSummaries
          };
        });
      });

      unlistenFns.push(unlistenTranslation, unlistenTranscript, unlistenVideo, unlistenSummary);
    })();

    return () => {
      unlistenFns.forEach((unlisten) => unlisten());
    };
  }, []);

  useEffect(() => {
    if (!error) {
      return;
    }

    const timeoutId = window.setTimeout(() => {
      setError(null);
    }, 3200);

    return () => window.clearTimeout(timeoutId);
  }, [error]);

  useEffect(() => {
    setCurrentPlaybackSeconds(detail?.video.playback_position_seconds ?? 0);
  }, [detail?.video.id, detail?.video.playback_position_seconds]);

  useEffect(() => {
    const handlePointerMove = (event: PointerEvent) => {
      const dragState = resizeDragStateRef.current;
      if (!dragState) {
        return;
      }

      const rawRatio = (event.clientY - dragState.boundsTop) / dragState.boundsHeight;
      const nextRatio = Math.min(0.78, Math.max(0.22, rawRatio));
      setVideoPaneRatio(nextRatio);
    };

    const stopDragging = (pointerId?: number) => {
      if (!resizeDragStateRef.current) {
        return;
      }

      if (typeof pointerId === "number" && resizeDragStateRef.current.pointerId !== pointerId) {
        return;
      }

      resizeDragStateRef.current = null;
      document.body.classList.remove("is-resizing-panels");
    };

    const handlePointerUp = (event: PointerEvent) => {
      stopDragging(event.pointerId);
    };

    const handlePointerCancel = (event: PointerEvent) => {
      stopDragging(event.pointerId);
    };

    window.addEventListener("pointermove", handlePointerMove);
    window.addEventListener("pointerup", handlePointerUp);
    window.addEventListener("pointercancel", handlePointerCancel);

    return () => {
      window.removeEventListener("pointermove", handlePointerMove);
      window.removeEventListener("pointerup", handlePointerUp);
      window.removeEventListener("pointercancel", handlePointerCancel);
      document.body.classList.remove("is-resizing-panels");
    };
  }, []);

  useEffect(() => {
    if (!summaryRequestVideoId) {
      return;
    }

    const statuses = Object.values(summaryStatusesByVideoId[summaryRequestVideoId] ?? {});
    if (statuses.some((status) => status === "running" || status === "pending")) {
      return;
    }

    setSummaryRequestVideoId(null);
  }, [summaryRequestVideoId, summaryStatusesByVideoId]);

  useEffect(() => {
    if (!detail) {
      return;
    }

    setSummaryStatusesByVideoId((current) => ({
      ...current,
      [detail.video.id]: Object.fromEntries(detail.summaries.map((summary) => [summary.id, summary.status]))
    }));
  }, [detail]);

  function filterVideos(records: VideoRecord[], filter: LibraryFilter, query: string): VideoRecord[] {
    return records.filter((video) => {
      const matchesFilter =
        filter === "all"
          ? video.library_state !== "deleted"
          : filter === "new"
            ? video.library_state === "new"
            : video.library_state === "deleted";

      if (!matchesFilter) {
        return false;
      }

      if (!query.trim()) {
        return true;
      }

      const needle = query.toLowerCase();
      return (
        video.title.toLowerCase().includes(needle) ||
        video.channel_name.toLowerCase().includes(needle) ||
        video.youtube_url.toLowerCase().includes(needle)
      );
    });
  }

  async function reloadVideos(preferredSelectedId?: string | null) {
    setLoading(true);
    setError(null);

    try {
      const records = await listVideos();
      setVideos(records);
      const visibleRecords = filterVideos(records, libraryFilter, search);
      setSelectedVideoId((current) => {
        const candidate = preferredSelectedId ?? current;
        if (candidate && visibleRecords.some((video) => video.id === candidate)) {
          return candidate;
        }

        return visibleRecords[0]?.id ?? null;
      });
      setDetail((current) => {
        if (!current) {
          return current;
        }

        return visibleRecords.some((video) => video.id === current.video.id) ? current : null;
      });
    } catch (reloadError) {
      setError(getErrorMessage(reloadError));
    } finally {
      setLoading(false);
    }
  }

  async function reloadSettings() {
    setSettingsLoading(true);

    try {
      const response = await getAppSettings();
      setSettings(response);
    } catch (settingsError) {
      setError(getErrorMessage(settingsError));
    } finally {
      setSettingsLoading(false);
    }
  }

  useEffect(() => {
    const visibleRecords = filterVideos(videos, libraryFilter, search);
    if (selectedVideoId && visibleRecords.some((video) => video.id === selectedVideoId)) {
      return;
    }

    const nextSelectedId = visibleRecords[0]?.id ?? null;
    setSelectedVideoId(nextSelectedId);
    setDetail((current) => {
      if (!current || current.video.id === nextSelectedId) {
        return current;
      }

      return null;
    });
  }, [videos, libraryFilter, search, selectedVideoId]);

  async function loadVideoDetail(videoId: string) {
    try {
      const response = await getVideoDetail(videoId);
      setDetail(response);
    } catch (detailError) {
      setError(getErrorMessage(detailError));
    }
  }

  function updateProfile(
    profileId: string,
    field: keyof Pick<LlmProfile, "name" | "base_url" | "api_key" | "model">,
    value: string
  ) {
    setSettings((current) => ({
      ...current,
      llm_profiles: current.llm_profiles.map((profile) =>
        profile.id === profileId ? { ...profile, [field]: value } : profile
      )
    }));
  }

  function handleAddProfile() {
    setSettings((current) => {
      const profile = createEmptyProfile(current.llm_profiles.length);
      const nextProfiles = [...current.llm_profiles, profile];

      return {
        ...current,
        llm_profiles: nextProfiles,
        translation_profile_id: current.translation_profile_id ?? profile.id,
        summary_profile_id: current.summary_profile_id ?? profile.id
      };
    });
  }

  function handleReadingLayout(mode: "maximize" | "minimize" | "restore") {
    if (mode === "maximize") {
      setVideoPaneCollapsed(true);
      setReadingPaneCollapsed(false);
      return;
    }

    if (mode === "minimize") {
      setReadingPaneCollapsed(true);
      setVideoPaneCollapsed(false);
      return;
    }

    setVideoPaneCollapsed(false);
    setReadingPaneCollapsed(false);
  }

  function handleResizePointerDown(event: ReactPointerEvent<HTMLButtonElement>) {
    if (videoPaneCollapsed || readingPaneCollapsed) {
      return;
    }

    const layoutElement = detailLayoutRef.current;
    if (!layoutElement) {
      return;
    }

    const bounds = layoutElement.getBoundingClientRect();
    if (bounds.height <= 0) {
      return;
    }

    resizeDragStateRef.current = {
      pointerId: event.pointerId,
      boundsTop: bounds.top,
      boundsHeight: bounds.height
    };

    event.currentTarget.setPointerCapture(event.pointerId);
    document.body.classList.add("is-resizing-panels");
  }

  const detailPaneClassName = [
    "detail-layout",
    videoPaneCollapsed ? "video-collapsed" : "",
    readingPaneCollapsed ? "reading-collapsed" : ""
  ]
    .filter(Boolean)
    .join(" ");
  const appShellClassName = ["app-shell", sidebarCollapsed ? "sidebar-collapsed" : ""].filter(Boolean).join(" ");

  function handleRemoveProfile(profileId: string) {
    setSettings((current) => {
      const nextProfiles = current.llm_profiles.filter((profile) => profile.id !== profileId);
      const fallbackProfileId = nextProfiles[0]?.id ?? null;

      return {
        llm_profiles: nextProfiles,
        translation_profile_id:
          current.translation_profile_id === profileId
            ? fallbackProfileId
            : current.translation_profile_id,
        summary_profile_id:
          current.summary_profile_id === profileId ? fallbackProfileId : current.summary_profile_id
      };
    });
  }

  async function handleSaveSettings(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setSavingSettings(true);
    setError(null);

    try {
      const saved = await saveAppSettings(settings);
      setSettings(saved);
      setActiveScreen("library");
    } catch (settingsError) {
      setError(getErrorMessage(settingsError));
    } finally {
      setSavingSettings(false);
    }
  }

  async function handleImport(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();

    if (!url.trim()) {
      return;
    }

    setImporting(true);
    setError(null);

    try {
      const response = await importVideo(url.trim(), importWithTranslation && hasTranslationProfileConfigured);
      setVideos((current) => mergeVideoRecord(current, response.video));
      setLibraryFilter("all");
      setSelectedVideoId(response.video.id);
      closeImportModal();
    } catch (importError) {
      const message = getErrorMessage(importError);
      setError(message);

      if (message === "This video already exist") {
        closeImportModal();
      }
    } finally {
      setImporting(false);
    }
  }

  function openImportModal() {
    setError(null);
    setImportWithTranslation(hasTranslationProfileConfigured);
    setIsImportModalOpen(true);
  }

  function closeImportModal() {
    setIsImportModalOpen(false);
    setUrl("");
    setImportWithTranslation(false);
  }

  async function handleStartTranslation(videoId: string) {
    if (!settings.translation_profile_id) {
      setError("Translation model is not configured. Open Settings and select a Translation LLM.");
      setActiveScreen("settings");
      return;
    }

    setError(null);
    setTranslationRequestVideoId(videoId);

    try {
      await startTranslation(videoId);
      setActiveTab("translation");
    } catch (translationError) {
      setError(getErrorMessage(translationError));
    } finally {
      setTranslationRequestVideoId((current) => (current === videoId ? null : current));
    }
  }

  async function handleRetryTranscript(videoId: string) {
    setError(null);
    setTranscriptRequestVideoId(videoId);

    try {
      await retryTranscriptFetch(videoId);
      setActiveTab("transcript");
    } catch (transcriptError) {
      setError(getErrorMessage(transcriptError));
    } finally {
      setTranscriptRequestVideoId((current) => (current === videoId ? null : current));
    }
  }

  async function handleTrashVideo(videoId: string) {
    setError(null);

    try {
      const updatedVideo = await trashVideo(videoId);
      setVideos((current) => mergeVideoRecord(current, updatedVideo));
    } catch (trashError) {
      setError(getErrorMessage(trashError));
    }
  }

  async function handleRestoreVideo(videoId: string) {
    setError(null);

    try {
      const updatedVideo = await restoreVideo(videoId);
      setVideos((current) => mergeVideoRecord(current, updatedVideo));
      setSelectedVideoId(updatedVideo.id);
    } catch (restoreError) {
      setError(getErrorMessage(restoreError));
    }
  }

  async function handleMarkVideoDone(videoId: string) {
    setError(null);

    try {
      const updatedVideo = await markVideoDone(videoId);
      setVideos((current) => mergeVideoRecord(current, updatedVideo));
      setSelectedVideoId(updatedVideo.id);
    } catch (markError) {
      setError(getErrorMessage(markError));
    }
  }

  async function handleMarkVideoNew(videoId: string) {
    setError(null);

    try {
      const updatedVideo = await markVideoNew(videoId);
      setVideos((current) => mergeVideoRecord(current, updatedVideo));
      setSelectedVideoId(updatedVideo.id);
    } catch (markError) {
      setError(getErrorMessage(markError));
    }
  }

  async function handleGenerateSummaries(videoId: string) {
    if (!settings.summary_profile_id) {
      setError("Summary model is not configured. Open Settings and select a Summarize LLM.");
      setActiveScreen("settings");
      return;
    }

    setError(null);
    setSummaryRequestVideoId(videoId);

    try {
      await generateSummaries(videoId);
      setActiveTab("summary");
    } catch (summaryError) {
      setSummaryRequestVideoId(null);
      setError(getErrorMessage(summaryError));
    }
  }

  const filteredVideos = filterVideos(videos, libraryFilter, search);

  const transcriptParagraphs = detail?.transcript
    ? buildTimedParagraphs(detail.transcript.timed_segments, detail.transcript.text, detail.transcript.id)
    : [];
  const transcriptText = detail?.transcript?.text.trim() ?? "";
  const transcriptCopyText = transcriptParagraphs.map((paragraph) => paragraph.text.trim()).filter(Boolean).join("\n\n");
  const notes = sortNotesByTimestamp(detail?.notes ?? []);
  const translationParagraphs =
    detail?.translations.map((translation) => ({
      translation,
      paragraphs: buildTranscriptParagraphs(translation.text)
    })) ?? [];
  const primaryTranslation = translationParagraphs[0] ?? null;
  const transcriptIsPending =
    detail?.transcript != null &&
    detail.transcript.fetch_status !== "completed" &&
    detail.transcript.fetch_status !== "failed";
  const transcriptIsReady =
    detail?.transcript?.fetch_status === "completed" && Boolean(detail.transcript.text.trim());
  const transcriptHasFailed = detail?.transcript?.fetch_status === "failed";
  const transcriptRetryInFlight = transcriptRequestVideoId === detail?.video.id;
  const translationIsRunning = detail?.translations.some(
    (translation) => translation.status === "pending" || translation.status === "running"
  ) ?? false;
  const hasCompletedTranslation =
    detail?.translations.some(
      (translation) => translation.status === "completed" && Boolean(translation.text.trim())
    ) ?? false;
  const hasTranslationProfileConfigured = Boolean(settings.translation_profile_id);
  const hasSummaryProfileConfigured = Boolean(settings.summary_profile_id);

  useEffect(() => {
    if (!hasTranslationProfileConfigured) {
      setImportWithTranslation(false);
    }
  }, [hasTranslationProfileConfigured]);

  const canStartTranslation =
    Boolean(detail) &&
    transcriptIsReady &&
    hasTranslationProfileConfigured &&
    !translationIsRunning &&
    translationRequestVideoId !== detail?.video.id;
  const sortedSummaries = [...(detail?.summaries ?? [])].sort((left, right) => {
    if (left.source_kind !== right.source_kind) {
      return left.source_kind === "transcript" ? -1 : 1;
    }

    return Date.parse(right.updated_at) - Date.parse(left.updated_at);
  });
  const visibleSummaries = sortedSummaries.filter(
    (summary) => summary.status === "completed" || summary.status === "failed"
  );
  const primarySummary = visibleSummaries[0] ?? null;
  const hasAnySummaries = sortedSummaries.length > 0;
  const summaryHasReturned = visibleSummaries.length > 0;
  const summaryIsGenerating =
    detail?.video.id === summaryRequestVideoId ||
    sortedSummaries.some((summary) => summary.status === "running" || summary.status === "pending");
  const summaryProcessingVideoIds = new Set(
    Object.entries(summaryStatusesByVideoId)
      .filter(([, statuses]) => Object.values(statuses).some((status) => status === "running" || status === "pending"))
      .map(([videoId]) => videoId)
  );
  const embedUrl = getEmbedUrl(detail?.video);
  const activeReadingSearchQuery = readingSearchOpen ? readingSearchQuery.trim() : "";
  const activeReadingMatchCount =
    activeTab === "transcript"
      ? transcriptParagraphs.reduce(
          (total, paragraph) => total + countSearchMatches(paragraph.text, activeReadingSearchQuery),
          0
        )
      : activeTab === "translation"
        ? translationParagraphs.reduce(
            (translationTotal, translation) =>
              translationTotal +
              translation.paragraphs.reduce(
                (paragraphTotal, paragraph) => paragraphTotal + countSearchMatches(paragraph, activeReadingSearchQuery),
                0
              ),
            0
          )
        : activeTab === "summary"
          ? visibleSummaries.reduce(
              (total, summary) => total + countSearchMatches(summary.text, activeReadingSearchQuery),
              0
            )
          : notes.reduce((total, note) => total + countSearchMatches(note.content, activeReadingSearchQuery), 0);
  const activeReadingDisplayIndex =
    activeReadingMatchCount > 0 ? ((readingSearchActiveIndex % activeReadingMatchCount) + activeReadingMatchCount) % activeReadingMatchCount : 0;
  activeReadingMatchCountRef.current = activeReadingMatchCount;
  readingSearchMatchRefs.current = [];
  transcriptParagraphRefs.current = transcriptParagraphs.map(
    (_, index) => transcriptParagraphRefs.current[index] ?? null
  );
  translationParagraphRefs.current = Object.fromEntries(
    translationParagraphs.map((translation) => [
      translation.translation.id,
      translation.paragraphs.map(
        (_, index) => translationParagraphRefs.current[translation.translation.id]?.[index] ?? null
      )
    ])
  );

  useEffect(() => {
    if (!readingSearchOpen) {
      return;
    }

    const focusId = window.requestAnimationFrame(() => {
      readingSearchInputRef.current?.focus();
      readingSearchInputRef.current?.select();
    });

    return () => window.cancelAnimationFrame(focusId);
  }, [readingSearchOpen]);

  useEffect(() => {
    if (!readingSearchOpen) {
      return;
    }

    if (activeReadingMatchCount <= 0) {
      setReadingSearchActiveIndex(0);
      return;
    }

    setReadingSearchActiveIndex((current) => {
      const normalizedCurrent = Number.isFinite(current) ? current : 0;
      return ((normalizedCurrent % activeReadingMatchCount) + activeReadingMatchCount) % activeReadingMatchCount;
    });
  }, [activeReadingMatchCount, activeTab, readingSearchOpen]);

  useEffect(() => {
    if (!readingSearchOpen || activeReadingMatchCount <= 0) {
      return;
    }

    const scrollId = window.requestAnimationFrame(() => {
      readingSearchMatchRefs.current[activeReadingDisplayIndex]?.scrollIntoView({
        behavior: "smooth",
        block: "center",
        inline: "nearest"
      });
    });

    return () => window.cancelAnimationFrame(scrollId);
  }, [activeReadingDisplayIndex, activeReadingMatchCount, activeReadingSearchQuery, readingSearchOpen]);

  function moveReadingSearch(direction: 1 | -1) {
    if (activeReadingMatchCount <= 0) {
      return;
    }

    setReadingSearchActiveIndex((current) => {
      const nextIndex = current + direction;
      return ((nextIndex % activeReadingMatchCount) + activeReadingMatchCount) % activeReadingMatchCount;
    });
  }

  function renderHighlightedText(text: string): ReactNode {
    const matches = findSearchMatchRanges(text, activeReadingSearchQuery);
    if (!matches.length) {
      return text;
    }

    const fragments: ReactNode[] = [];
    let cursor = 0;

    matches.forEach((match, index) => {
      if (cursor < match.start) {
        fragments.push(text.slice(cursor, match.start));
      }

      const matchIndex = readingSearchMatchRefs.current.length;
      const isActive = matchIndex === activeReadingDisplayIndex;
      fragments.push(
        <mark
          key={`${match.start}-${match.end}-${index}`}
          ref={(element) => {
            readingSearchMatchRefs.current[matchIndex] = element;
          }}
          className={`reading-search-hit ${isActive ? "active" : ""}`}
        >
          {text.slice(match.start, match.end)}
        </mark>
      );
      cursor = match.end;
    });

    if (cursor < text.length) {
      fragments.push(text.slice(cursor));
    }

    return fragments;
  }

  function handlePlaybackPositionChange(updatedVideo: VideoRecord) {
    setVideos((current) => mergeVideoRecord(current, updatedVideo));
    setCurrentPlaybackSeconds(updatedVideo.playback_position_seconds);
    setDetail((current) => {
      if (!current || current.video.id !== updatedVideo.id) {
        return current;
      }

      return {
        ...current,
        video: updatedVideo
      };
    });
  }

  function jumpToPlaybackPosition(seconds: number) {
    const normalizedSeconds = Math.max(0, Math.floor(seconds));
    setCurrentPlaybackSeconds(normalizedSeconds);
    setSeekTargetSeconds(null);
    window.requestAnimationFrame(() => {
      setSeekTargetSeconds(normalizedSeconds);
    });
  }

  function scrollToTranscriptPosition() {
    const targetIndex = findTimedParagraphIndex(transcriptParagraphs, currentPlaybackSeconds);
    if (targetIndex < 0) {
      return;
    }

    transcriptParagraphRefs.current[targetIndex]?.scrollIntoView({
      behavior: "smooth",
      block: "center"
    });
  }

  function scrollToTranslationPosition(translationId: string, paragraphCount: number) {
    if (!paragraphCount) {
      return;
    }

    const transcriptIndex = findTimedParagraphIndex(transcriptParagraphs, currentPlaybackSeconds);
    const targetIndex =
      transcriptIndex >= 0
        ? mapTranscriptIndexToTranslationIndex(
            transcriptIndex,
            transcriptParagraphs.length,
            paragraphCount
          )
        : 0;

    if (targetIndex < 0) {
      return;
    }

    translationParagraphRefs.current[translationId]?.[targetIndex]?.scrollIntoView({
      behavior: "smooth",
      block: "center"
    });
  }

  async function handleCopyContent(sectionKey: string, text: string) {
    const normalizedText = text.trim();
    if (!normalizedText) {
      return;
    }

    try {
      await navigator.clipboard.writeText(normalizedText);
      setCopiedSectionKey(sectionKey);
      setError(null);
    } catch (copyError) {
      setError(getErrorMessage(copyError));
    }
  }

  async function handleCreateNote() {
    if (!detail || savingNote) {
      return;
    }

    const content = noteDraft.trim();
    if (!content) {
      return;
    }

    setSavingNote(true);
    setError(null);

    try {
      const note = await createNote(detail.video.id, currentPlaybackSeconds, content);
      setDetail((current) => {
        if (!current || current.video.id !== note.video_id) {
          return current;
        }

        return {
          ...current,
          notes: sortNotesByTimestamp([...current.notes.filter((currentNote) => currentNote.id !== note.id), note])
        };
      });
      setNoteDraft("");
    } catch (createNoteError) {
      setError(getErrorMessage(createNoteError));
    } finally {
      setSavingNote(false);
    }
  }

  async function handleDeleteNote(noteId: string) {
    if (!detail || deletingNoteId) {
      return;
    }

    setDeletingNoteId(noteId);
    setError(null);

    try {
      await deleteNote(noteId);
      setDetail((current) => {
        if (!current) {
          return current;
        }

        return {
          ...current,
          notes: current.notes.filter((note) => note.id !== noteId)
        };
      });
    } catch (deleteNoteError) {
      setError(getErrorMessage(deleteNoteError));
    } finally {
      setDeletingNoteId(null);
    }
  }

  function renderReadingWindowControls() {
    return (
      <div className="window-controls" aria-label="Reading layout controls">
        <button
          className={`window-control window-control-close ${readingPaneCollapsed ? "active" : ""}`}
          type="button"
          onClick={() => handleReadingLayout("minimize")}
          aria-label="Minimize text panel"
          title="Minimize text panel"
        />
        <button
          className={`window-control window-control-maximize ${videoPaneCollapsed ? "active" : ""}`}
          type="button"
          onClick={() => handleReadingLayout("maximize")}
          aria-label="Maximize text panel"
          title="Maximize text panel"
        />
        <button
          className={`window-control window-control-restore ${
            !videoPaneCollapsed && !readingPaneCollapsed ? "active" : ""
          }`}
          type="button"
          onClick={() => handleReadingLayout("restore")}
          aria-label="Restore split view"
          title="Restore split view"
        />
      </div>
    );
  }

  function openSettingsForMissingProfile(target: "translation" | "summary") {
    setError(
      target === "translation"
        ? "Translation model is not configured. Open Settings and select a Translation LLM."
        : "Summary model is not configured. Open Settings and select a Summarize LLM."
    );
    setActiveScreen("settings");
  }

  function handleTabChange(nextTab: ReadingTab) {
    if (nextTab === "translation" && !hasTranslationProfileConfigured) {
      openSettingsForMissingProfile("translation");
      return;
    }

    if (nextTab === "summary" && !hasSummaryProfileConfigured) {
      openSettingsForMissingProfile("summary");
      return;
    }

    setError(null);
    setActiveTab(nextTab);
  }

  function renderReadingActions() {
    if (activeTab === "transcript") {
      return (
        <div className="reading-header-actions">
          {transcriptText ? (
            <button
              className="secondary-button reading-action-button"
              type="button"
              onClick={() => void handleCopyContent("transcript", transcriptCopyText)}
            >
              {copiedSectionKey === "transcript" ? "Copied" : "Copy"}
            </button>
          ) : null}
          <button
            className="secondary-button reading-action-button"
            type="button"
            onClick={scrollToTranscriptPosition}
            disabled={!transcriptParagraphs.length}
            aria-label="Jump to current playback position"
          >
            Now
          </button>
        </div>
      );
    }

    if (activeTab === "translation" && primaryTranslation) {
      return (
        <div className="reading-header-actions">
          {primaryTranslation.translation.text.trim() ? (
            <button
              className="secondary-button reading-action-button"
              type="button"
              onClick={() =>
                void handleCopyContent(
                  `translation-${primaryTranslation.translation.id}`,
                  primaryTranslation.translation.text
                )
              }
            >
              {copiedSectionKey === `translation-${primaryTranslation.translation.id}` ? "Copied" : "Copy"}
            </button>
          ) : null}
          <button
            className="secondary-button reading-action-button"
            type="button"
            onClick={() =>
              scrollToTranslationPosition(primaryTranslation.translation.id, primaryTranslation.paragraphs.length)
            }
            disabled={!primaryTranslation.paragraphs.length}
            aria-label="Jump to current playback position"
          >
            Now
          </button>
        </div>
      );
    }

    if (activeTab === "summary" && primarySummary?.text.trim()) {
      return (
        <div className="reading-header-actions">
          <button
            className="secondary-button reading-action-button"
            type="button"
            onClick={() => void handleCopyContent(`summary-${primarySummary.id}`, primarySummary.text)}
          >
            {copiedSectionKey === `summary-${primarySummary.id}` ? "Copied" : "Copy"}
          </button>
        </div>
      );
    }

    return null;
  }

  const readingActions = renderReadingActions();

  function renderReadingSearchBar() {
    if (!detail || !readingSearchOpen) {
      return null;
    }

    return (
      <div className="reading-search-bar" role="search" aria-label="Search in current document">
        <input
          ref={readingSearchInputRef}
          className="text-input reading-search-input"
          type="text"
          value={readingSearchQuery}
          onChange={(event) => {
            setReadingSearchQuery(event.target.value);
            setReadingSearchActiveIndex(0);
          }}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              setReadingSearchOpen(false);
              return;
            }

            if (event.key === "Escape") {
              event.preventDefault();
              setReadingSearchOpen(false);
            }
          }}
          placeholder={`Search ${activeTab}`}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
        />
        <span className="reading-search-status" aria-live="polite">
          {activeReadingSearchQuery
            ? activeReadingMatchCount
              ? `${activeReadingDisplayIndex + 1}/${activeReadingMatchCount}`
              : "0/0"
            : "Type to search"}
        </span>
        <button
          className="secondary-button reading-search-nav"
          type="button"
          onClick={() => moveReadingSearch(-1)}
          disabled={activeReadingMatchCount <= 0}
          aria-label="Previous match"
        >
          Prev
        </button>
        <button
          className="secondary-button reading-search-nav"
          type="button"
          onClick={() => moveReadingSearch(1)}
          disabled={activeReadingMatchCount <= 0}
          aria-label="Next match"
        >
          Next
        </button>
        <button
          className="secondary-button reading-search-close"
          type="button"
          onClick={() => setReadingSearchOpen(false)}
          aria-label="Close search"
        >
          Done
        </button>
      </div>
    );
  }

  function renderNotesPane() {
    return (
      <div className="notes-pane">
        <div className="notes-list" role="list" aria-label="Video notes">
          {notes.length ? (
            notes.map((note) => (
              <article key={note.id} className="note-card" role="listitem">
                <button
                  className="note-timestamp"
                  type="button"
                  onClick={() => jumpToPlaybackPosition(note.timestamp_seconds)}
                >
                  {formatTimestamp(note.timestamp_seconds)}
                </button>
                <div className="note-content">
                  <p>{renderHighlightedText(note.content)}</p>
                </div>
                <button
                  type="button"
                  className="library-item-action library-item-action-delete note-delete-button"
                  aria-label="Delete note"
                  onClick={() => void handleDeleteNote(note.id)}
                  disabled={deletingNoteId === note.id}
                >
                  <LibraryActionIcon action="delete" />
                </button>
              </article>
            ))
          ) : (
            <p className="empty-state">No notes yet. Press Enter to capture a note at the current playback time.</p>
          )}
        </div>

        <div className="notes-composer">
          <textarea
            className="text-input notes-input"
            value={noteDraft}
            onChange={(event) => setNoteDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.shiftKey) {
                event.preventDefault();
                void handleCreateNote();
              }
            }}
            placeholder="Write a note. Enter to save, Shift+Enter for a new line."
            rows={3}
            disabled={!detail || savingNote}
          />
        </div>
      </div>
    );
  }

  function renderSettingsScreen() {
    return (
      <section className="content-pane settings-pane">
        <form className="settings-form" onSubmit={handleSaveSettings}>
          <div className="settings-header">
            <div className="modal-copy">
              <span className="eyebrow">Configuration</span>
              <h2>LLM Profiles</h2>
              <p className="status-note">
                Configure model endpoint, key and default usage. API keys are stored in macOS Keychain.
              </p>
            </div>
            <div className="modal-actions settings-actions">
              <button
                className="secondary-button"
                type="button"
                onClick={() => setActiveScreen("library")}
                disabled={savingSettings}
              >
                Close
              </button>
              <button className="primary-button" type="submit" disabled={savingSettings || settingsLoading}>
                {savingSettings ? "Saving..." : "Save"}
              </button>
            </div>
          </div>

          {settingsLoading ? <p className="empty-state">Loading configuration...</p> : null}

          {!settingsLoading ? (
            <>
              <section className="document-card settings-card">
                <div className="settings-card-header">
                  <div>
                    <span className="eyebrow">Defaults</span>
                    <h3>Task Routing</h3>
                  </div>
                </div>

                <div className="settings-grid">
                  <label className="settings-field">
                    <span>Translation LLM</span>
                    <select
                      className="text-input settings-select"
                      value={settings.translation_profile_id ?? ""}
                      onChange={(event) =>
                        setSettings((current) => ({
                          ...current,
                          translation_profile_id: event.target.value || null
                        }))
                      }
                    >
                      <option value="">Not selected</option>
                      {settings.llm_profiles.map((profile) => (
                        <option key={profile.id} value={profile.id}>
                          {profile.name}
                        </option>
                      ))}
                    </select>
                  </label>

                  <label className="settings-field">
                    <span>Summarize LLM</span>
                    <select
                      className="text-input settings-select"
                      value={settings.summary_profile_id ?? ""}
                      onChange={(event) =>
                        setSettings((current) => ({
                          ...current,
                          summary_profile_id: event.target.value || null
                        }))
                      }
                    >
                      <option value="">Not selected</option>
                      {settings.llm_profiles.map((profile) => (
                        <option key={profile.id} value={profile.id}>
                          {profile.name}
                        </option>
                      ))}
                    </select>
                  </label>
                </div>
              </section>

              <section className="settings-profile-list">
                {settings.llm_profiles.map((profile, index) => (
                  <article key={profile.id} className="document-card settings-card">
                    <div className="settings-card-header">
                      <div>
                        <span className="eyebrow">LLM {index + 1}</span>
                        <h3>{profile.name || `LLM ${index + 1}`}</h3>
                      </div>
                      <button
                        className="secondary-button destructive-button"
                        type="button"
                        onClick={() => handleRemoveProfile(profile.id)}
                        disabled={savingSettings}
                      >
                        Remove
                      </button>
                    </div>

                    <div className="settings-grid">
                      <label className="settings-field">
                        <span>Name</span>
                        <input
                          className="text-input"
                          type="text"
                          value={profile.name}
                          onChange={(event) => updateProfile(profile.id, "name", event.target.value)}
                        />
                      </label>

                      <label className="settings-field">
                        <span>Model</span>
                        <input
                          className="text-input"
                          type="text"
                          value={profile.model}
                          onChange={(event) => updateProfile(profile.id, "model", event.target.value)}
                        />
                      </label>

                      <label className="settings-field settings-field-wide">
                        <span>URL</span>
                        <input
                          className="text-input"
                          type="url"
                          placeholder="https://..."
                          value={profile.base_url}
                          onChange={(event) => updateProfile(profile.id, "base_url", event.target.value)}
                        />
                      </label>

                      <label className="settings-field settings-field-wide">
                        <span>API Key</span>
                        <input
                          className="text-input"
                          type="password"
                          value={profile.api_key}
                          onChange={(event) => updateProfile(profile.id, "api_key", event.target.value)}
                        />
                      </label>
                    </div>
                  </article>
                ))}
              </section>

              <div className="settings-footer">
                <button className="secondary-button" type="button" onClick={handleAddProfile} disabled={savingSettings}>
                  Add LLM
                </button>
              </div>
            </>
          ) : null}
        </form>
      </section>
    );
  }

  return (
    <main className={appShellClassName}>
      {!sidebarCollapsed ? (
        <section className="sidebar">
          <div className="library-toolbar">
            <input
              className="text-input"
              type="search"
              placeholder="Search title, channel, URL"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
            />
            <button className="icon-button" type="button" aria-label="Add YouTube video" onClick={openImportModal}>
              +
            </button>
          </div>

          <div className="tab-switcher" role="tablist" aria-label="Library scope">
            <button
              type="button"
              role="tab"
              aria-selected={libraryFilter === "all"}
              className={`tab-button ${libraryFilter === "all" ? "active" : ""}`}
              onClick={() => setLibraryFilter("all")}
            >
              All
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={libraryFilter === "new"}
              className={`tab-button ${libraryFilter === "new" ? "active" : ""}`}
              onClick={() => setLibraryFilter("new")}
            >
              New
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={libraryFilter === "deleted"}
              className={`tab-button ${libraryFilter === "deleted" ? "active" : ""}`}
              onClick={() => setLibraryFilter("deleted")}
            >
              Deleted
            </button>
          </div>

          <div className="library-list">
            {loading ? <p className="empty-state">Loading library...</p> : null}

            {!loading && filteredVideos.length === 0 ? (
              <p className="empty-state">No videos match the current search.</p>
            ) : null}

            {filteredVideos.map((video) => (
              <div
                key={video.id}
                className={`library-item status-${video.status} ${video.id === selectedVideoId ? "selected" : ""}`}
              >
                <button
                  type="button"
                  className="library-item-main"
                  onClick={() => setSelectedVideoId(video.id)}
                >
                  <div className="library-item-header">
                    <strong className="library-item-title">{video.title}</strong>
                    {isVideoProcessing(video, summaryProcessingVideoIds, summaryRequestVideoId) ? (
                      <span className="library-item-spinner" aria-hidden="true" />
                    ) : null}
                  </div>
                  <div className="library-item-meta">
                    <span className="library-item-channel">{video.channel_name}</span>
                    <span className="library-item-duration">{formatDuration(video.duration_seconds)}</span>
                  </div>
                </button>

                <div className="library-item-actions">
                  {video.library_state === "deleted" ? (
                    <button
                      type="button"
                      className="library-item-action library-item-action-restore"
                      aria-label="Restore video"
                      onClick={() => {
                        setSelectedVideoId(video.id);
                        void handleRestoreVideo(video.id);
                      }}
                    >
                      <LibraryActionIcon action="restore" />
                    </button>
                  ) : null}

                  {video.library_state === "new" ? (
                    <>
                      <button
                        type="button"
                        className="library-item-action library-item-action-delete"
                        aria-label="Delete video"
                        onClick={() => {
                          setSelectedVideoId(video.id);
                          void handleTrashVideo(video.id);
                        }}
                      >
                        <LibraryActionIcon action="delete" />
                      </button>
                      <button
                        type="button"
                        className="library-item-action library-item-action-done"
                        aria-label="Mark video done"
                        onClick={() => {
                          setSelectedVideoId(video.id);
                          void handleMarkVideoDone(video.id);
                        }}
                      >
                        <LibraryActionIcon action="done" />
                      </button>
                    </>
                  ) : null}

                  {video.library_state === "done" ? (
                    <>
                      <button
                        type="button"
                        className="library-item-action library-item-action-undo"
                        aria-label="Mark video as new"
                        onClick={() => {
                          setSelectedVideoId(video.id);
                          void handleMarkVideoNew(video.id);
                        }}
                      >
                        <LibraryActionIcon action="undo" />
                      </button>
                      <button
                        type="button"
                        className="library-item-action library-item-action-delete"
                        aria-label="Delete video"
                        onClick={() => {
                          setSelectedVideoId(video.id);
                          void handleTrashVideo(video.id);
                        }}
                      >
                        <LibraryActionIcon action="delete" />
                      </button>
                    </>
                  ) : null}
                </div>
              </div>
            ))}
          </div>
        </section>
      ) : null}

      {activeScreen === "settings" ? renderSettingsScreen() : (
      <section className="content-pane detail-pane">
        <div ref={detailLayoutRef} className={detailPaneClassName}>
          {!videoPaneCollapsed ? (
            <section
              className="detail-section detail-section-video"
              style={!readingPaneCollapsed ? { flex: `${videoPaneRatio} 1 0` } : undefined}
            >
              <div className="video-card">
                {embedUrl ? (
                  <VideoPlayer
                    key={detail?.video.id}
                    video={detail!.video}
                    seekToSeconds={seekTargetSeconds}
                    onPlaybackPositionChange={handlePlaybackPositionChange}
                    onPlaybackObservedChange={setCurrentPlaybackSeconds}
                    onError={(message) => setError(message)}
                  />
                ) : (
                  <div className="video-empty-state">
                    <span className="eyebrow">Video Player</span>
                    <h2>{detail?.video.title ?? "Select a video"}</h2>
                    <p>
                      {detail
                        ? "This record does not have a playable YouTube video id yet."
                        : "Select a video to start playback."}
                    </p>
                  </div>
                )}
              </div>
            </section>
          ) : null}

          {!videoPaneCollapsed && !readingPaneCollapsed ? (
            <button
              type="button"
              className="detail-resize-handle"
              onPointerDown={handleResizePointerDown}
              aria-label="Resize video and reading panes"
            >
              <span />
            </button>
          ) : null}

          <section
            className={`detail-section detail-section-reading ${readingPaneCollapsed ? "collapsed" : ""}`}
            style={!videoPaneCollapsed && !readingPaneCollapsed ? { flex: `${1 - videoPaneRatio} 1 0` } : undefined}
          >
            {!readingPaneCollapsed ? (
              <div className="detail-content reading-shell">
                <div className="detail-tabs reading-shell-header">
                  <div className="detail-tabs-row">
                    {renderReadingWindowControls()}
                    <div className="reading-tabs-group">
                      {readingActions}
                      <div className="tab-switcher" role="tablist" aria-label="Video content">
                        <button
                          type="button"
                          role="tab"
                          aria-selected={activeTab === "transcript"}
                          className={`tab-button ${activeTab === "transcript" ? "active" : ""}`}
                          onClick={() => setActiveTab("transcript")}
                        >
                          Transcript
                        </button>
                        <button
                          type="button"
                          role="tab"
                          aria-selected={activeTab === "translation"}
                          className={`tab-button ${activeTab === "translation" ? "active" : ""}`}
                          onClick={() => handleTabChange("translation")}
                        >
                          Translation
                        </button>
                        <button
                          type="button"
                          role="tab"
                          aria-selected={activeTab === "summary"}
                          className={`tab-button ${activeTab === "summary" ? "active" : ""}`}
                          onClick={() => handleTabChange("summary")}
                        >
                          Summary
                        </button>
                        <button
                          type="button"
                          role="tab"
                          aria-selected={activeTab === "notes"}
                          className={`tab-button ${activeTab === "notes" ? "active" : ""}`}
                          onClick={() => handleTabChange("notes")}
                        >
                          Notes
                        </button>
                      </div>
                    </div>
                  </div>
                  {renderReadingSearchBar()}
                </div>

                <div
                  className={`pane-body reading-pane-body ${
                    activeTab === "translation" || activeTab === "summary" ? "translations-stack" : ""
                  }`}
                >
                  {activeTab === "notes" ? (
                    renderNotesPane()
                  ) : (
                    <div className="reading-scroll-area">
                      {activeTab === "transcript" ? (
                      detail?.transcript ? (
                        <article className="reading-surface">
                          <ProgressHeader
                            title="Transcript"
                            progress={detail.transcript.progress}
                            status={detail.transcript.fetch_status}
                            wordCount={detail.transcript.word_count}
                            durationMs={detail.transcript.duration_ms}
                            error={detail.transcript.fetch_status === "failed" ? detail.transcript.fetch_error : null}
                          />
                          {transcriptHasFailed ? (
                            <div className="tab-panel-actions panel-empty-actions">
                              <button
                                className="primary-button"
                                type="button"
                                onClick={() => detail && void handleRetryTranscript(detail.video.id)}
                                disabled={transcriptRetryInFlight}
                              >
                                {transcriptRetryInFlight ? "Retrying..." : "Retry transcript"}
                              </button>
                            </div>
                          ) : null}
                          <div className="reading-flow">
                            {transcriptParagraphs.map((paragraph, index) => (
                              <p
                                key={paragraph.id}
                                ref={(element) => {
                                  transcriptParagraphRefs.current[index] = element;
                                }}
                              >
                                {renderHighlightedText(paragraph.text)}
                              </p>
                            ))}
                          </div>
                        </article>
                      ) : (
                        <p className="empty-state">Transcript content will appear here after import.</p>
                      )
                    ) : activeTab === "translation" ? (
                      <>
                      {!hasCompletedTranslation ? (
                        <div className="tab-panel-actions panel-empty-actions">
                          <button
                            className="primary-button"
                            type="button"
                              onClick={() => detail && void handleStartTranslation(detail.video.id)}
                              disabled={!canStartTranslation}
                            >
                              {translationRequestVideoId === detail?.video.id || translationIsRunning
                                ? "Translating..."
                                : "Translate"}
                            </button>
                          </div>
                        ) : null}
                        {translationParagraphs.length ? (
                          translationParagraphs.map((translation) => (
                            <article key={translation.translation.id} className="reading-surface">
                              <ProgressHeader
                                title="Translation"
                                progress={translation.translation.progress}
                                status={translation.translation.status}
                                wordCount={translation.translation.word_count}
                                durationMs={translation.translation.duration_ms}
                                error={
                                  translation.translation.status === "failed"
                                    ? translation.translation.error_message
                                    : null
                                }
                              />
                              <div className="reading-flow">
                                {translation.paragraphs.map((paragraph, index) => (
                                  <p
                                    key={`${translation.translation.id}-${index}`}
                                    ref={(element) => {
                                      const refs = translationParagraphRefs.current[translation.translation.id] ?? [];
                                      refs[index] = element;
                                      translationParagraphRefs.current[translation.translation.id] = refs;
                                    }}
                                  >
                                    {renderHighlightedText(paragraph)}
                                  </p>
                                ))}
                              </div>
                            </article>
                          ))
                        ) : transcriptIsPending ? (
                          <div className="panel-empty-state">
                            <p className="empty-state">Waiting for the transcript to be completed.</p>
                          </div>
                        ) : (
                          <div className="panel-empty-state">
                            <p className="empty-state">No translation variants yet.</p>
                          </div>
                        )}
                      </>
                    ) : activeTab === "summary" ? (
                      <div className="summary-pane">
                      {!hasAnySummaries ? (
                        <div className="summary-hero panel-empty-actions">
                          <button
                            className="primary-button"
                            type="button"
                              onClick={() => detail && void handleGenerateSummaries(detail.video.id)}
                              disabled={!detail || !transcriptIsReady || summaryIsGenerating}
                            >
                              {summaryIsGenerating ? "Generating..." : "Generate summary"}
                            </button>
                          </div>
                        ) : null}

                        {!summaryHasReturned && summaryIsGenerating ? (
                          <div className="summary-loading" aria-live="polite">
                            <span className="summary-spinner" aria-hidden="true" />
                            <p className="empty-state">Summaries are being generated.</p>
                          </div>
                        ) : null}

                        {!summaryHasReturned && !summaryIsGenerating ? (
                          <p className="empty-state summary-empty">
                            Generate summary to create a concise overview for this video.
                          </p>
                        ) : null}

                        {visibleSummaries.map((summary) => (
                          <article key={summary.id} className="reading-surface summary-card">
                            <div className="summary-card-header">
                              <span className="eyebrow">
                                {summary.source_kind === "transcript" ? "Transcript Summary" : "Translation Summary"}
                              </span>
                              <span className="summary-language">{summary.source_language}</span>
                            </div>
                            <div className="reading-flow">
                              <p>{renderHighlightedText(summary.text)}</p>
                            </div>
                          </article>
                        ))}

                        {hasAnySummaries ? (
                          <div className="summary-footer">
                            <button
                              className="secondary-button"
                              type="button"
                              onClick={() => detail && void handleGenerateSummaries(detail.video.id)}
                              disabled={!detail || summaryIsGenerating}
                            >
                              {summaryIsGenerating ? "Regenerating..." : "Regenerate summary"}
                            </button>
                          </div>
                        ) : null}

                        {summaryHasReturned && summaryIsGenerating ? (
                          <div className="summary-inline-loading" aria-live="polite">
                            <span className="summary-spinner" aria-hidden="true" />
                            <span>Waiting for the remaining summary...</span>
                          </div>
                        ) : null}
                      </div>
                    ) : null}
                    </div>
                  )}
                </div>
              </div>
            ) : (
              <div className="detail-collapsed-bar detail-collapsed-bar-reading">
                <div className="detail-collapsed-copy">
                  {renderReadingWindowControls()}
                  <span className="detail-section-label">Text hidden</span>
                </div>
              </div>
            )}
          </section>
        </div>
      </section>
      )}

      {error ? <div className="error-banner">{error}</div> : null}

      {isImportModalOpen ? (
        <div className="modal-backdrop" role="presentation" onClick={() => !importing && closeImportModal()}>
          <div
            className="modal-card"
            role="dialog"
            aria-modal="true"
            aria-labelledby="import-modal-title"
            onClick={(event) => event.stopPropagation()}
          >
            <form className="modal-form" onSubmit={handleImport}>
              <div className="modal-copy">
                <span className="eyebrow">Import Video</span>
                <h2 id="import-modal-title">Add YouTube URL</h2>
              </div>
              <input
                id="youtube-url"
                className="text-input"
                type="url"
                placeholder="https://www.youtube.com/watch?v=..."
                value={url}
                onChange={(event) => setUrl(event.target.value)}
                autoFocus
              />
              <label className="checkbox-field" htmlFor="import-translate">
                <input
                  id="import-translate"
                  type="checkbox"
                  checked={importWithTranslation}
                  disabled={!hasTranslationProfileConfigured}
                  onChange={(event) => setImportWithTranslation(event.target.checked)}
                />
                <span>Translate after transcript is ready</span>
              </label>
              {!hasTranslationProfileConfigured ? (
                <p className="empty-state">Configure a Translation LLM in Settings to enable auto-translate on import.</p>
              ) : null}
              <div className="modal-actions">
                <button className="secondary-button" type="button" onClick={closeImportModal} disabled={importing}>
                  Cancel
                </button>
                <button className="primary-button" type="submit" disabled={importing}>
                  {importing ? "Importing..." : "Confirm"}
                </button>
              </div>
            </form>
          </div>
        </div>
      ) : null}
    </main>
  );
}
