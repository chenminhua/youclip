import { FormEvent, useEffect, useState } from "react";
import { getVideoDetail, importVideo, listVideos } from "./api";
import type { VideoDetail, VideoRecord } from "./types";

function formatDuration(durationSeconds: number | null): string {
  if (!durationSeconds) {
    return "Unknown length";
  }

  const minutes = Math.floor(durationSeconds / 60);
  const seconds = durationSeconds % 60;
  return `${minutes}:${seconds.toString().padStart(2, "0")}`;
}

function getEmbedUrl(video: VideoRecord | null | undefined): string | null {
  if (!video?.youtube_video_id) {
    return null;
  }

  return `https://www.youtube-nocookie.com/embed/${video.youtube_video_id}?rel=0`;
}

function isVideoProcessing(status: VideoRecord["status"]): boolean {
  return status !== "completed" && status !== "failed";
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

export default function App() {
  const [videos, setVideos] = useState<VideoRecord[]>([]);
  const [selectedVideoId, setSelectedVideoId] = useState<string | null>(null);
  const [detail, setDetail] = useState<VideoDetail | null>(null);
  const [activeTab, setActiveTab] = useState<"transcript" | "translation">("transcript");
  const [url, setUrl] = useState("");
  const [isImportModalOpen, setIsImportModalOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [loading, setLoading] = useState(true);
  const [importing, setImporting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void bootstrap();
  }, []);

  useEffect(() => {
    if (!selectedVideoId) {
      return;
    }

    void loadVideoDetail(selectedVideoId);
    setActiveTab("transcript");
  }, [selectedVideoId]);

  useEffect(() => {
    if (!selectedVideoId) {
      return;
    }

    const intervalId = window.setInterval(() => {
      void refreshSelectedVideo(selectedVideoId);
    }, 2000);

    return () => window.clearInterval(intervalId);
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

  async function bootstrap() {
    setLoading(true);
    setError(null);

    try {
      const records = await listVideos();
      setVideos(records);
      setSelectedVideoId((current) => current ?? records[0]?.id ?? null);
    } catch (bootstrapError) {
      setError((bootstrapError as Error).message);
    } finally {
      setLoading(false);
    }
  }

  async function loadVideoDetail(videoId: string) {
    try {
      const response = await getVideoDetail(videoId);
      setDetail(response);
    } catch (detailError) {
      setError((detailError as Error).message);
    }
  }

  async function refreshSelectedVideo(videoId: string) {
    try {
      const [records, response] = await Promise.all([listVideos(), getVideoDetail(videoId)]);
      setVideos(records);
      setDetail(response);
    } catch (refreshError) {
      setError((refreshError as Error).message);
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
      const response = await importVideo(url.trim());
      setVideos((current) => [response.video, ...current]);
      setSelectedVideoId(response.video.id);
      closeImportModal();
    } catch (importError) {
      setError((importError as Error).message);
    } finally {
      setImporting(false);
    }
  }

  function openImportModal() {
    setError(null);
    setIsImportModalOpen(true);
  }

  function closeImportModal() {
    setIsImportModalOpen(false);
    setUrl("");
  }

  const filteredVideos = videos.filter((video) => {
    if (!search.trim()) {
      return true;
    }

    const needle = search.toLowerCase();
    return (
      video.title.toLowerCase().includes(needle) ||
      video.channel_name.toLowerCase().includes(needle) ||
      video.youtube_url.toLowerCase().includes(needle)
    );
  });

  const transcriptParagraphs = detail?.transcript ? buildTranscriptParagraphs(detail.transcript.text) : [];
  const translationParagraphs = detail?.translations.map((translation) => ({
    id: translation.id,
    paragraphs: buildTranscriptParagraphs(translation.text)
  })) ?? [];
  const embedUrl = getEmbedUrl(detail?.video);

  return (
    <main className="app-shell">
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

        <div className="library-list">
          {loading ? <p className="empty-state">Loading library...</p> : null}

          {!loading && filteredVideos.length === 0 ? (
            <p className="empty-state">No videos match the current search.</p>
          ) : null}

          {filteredVideos.map((video) => (
            <button
              key={video.id}
              type="button"
              className={`library-item status-${video.status} ${video.id === selectedVideoId ? "selected" : ""}`}
              onClick={() => setSelectedVideoId(video.id)}
            >
              <div className="library-item-header">
                <strong className="library-item-title">{video.title}</strong>
                {isVideoProcessing(video.status) ? <span className="library-item-spinner" aria-hidden="true" /> : null}
              </div>
              <div className="library-item-meta">
                <span>{video.channel_name}</span>
                <span>{formatDuration(video.duration_seconds)}</span>
              </div>
            </button>
          ))}
        </div>
      </section>

      <section className="content-pane detail-pane">
        <div className="video-card">
          {embedUrl ? (
            <iframe
              className="video-embed"
              src={embedUrl}
              title={detail?.video.title ?? "YouTube video player"}
              allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; web-share"
              referrerPolicy="strict-origin-when-cross-origin"
              allowFullScreen
            />
          ) : (
            <div className="video-empty-state">
              <span className="eyebrow">Video Player</span>
              <h2>{detail?.video.title ?? "Select a video"}</h2>
              <p>{detail ? "This record does not have a playable YouTube video id yet." : "Select a video to start playback."}</p>
            </div>
          )}
        </div>

        <div className="detail-content">
          <div className="detail-tabs">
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
                onClick={() => setActiveTab("translation")}
              >
                Translation
              </button>
            </div>
          </div>

          <div className={`pane-body ${activeTab === "translation" ? "translations-stack" : ""}`}>
            {activeTab === "transcript" ? (
              detail?.transcript ? (
                <article className="document-card reading-card">
                  <div className="reading-flow">
                    {transcriptParagraphs.map((paragraph, index) => (
                      <p key={`${detail.transcript?.id ?? "transcript"}-${index}`}>{paragraph}</p>
                    ))}
                  </div>
                </article>
              ) : (
                <p className="empty-state">Transcript content will appear here after import.</p>
              )
            ) : (
              <>
                {translationParagraphs.length ? (
                  translationParagraphs.map((translation) => (
                    <article key={translation.id} className="document-card reading-card">
                      <div className="reading-flow">
                        {translation.paragraphs.map((paragraph, index) => (
                          <p key={`${translation.id}-${index}`}>{paragraph}</p>
                        ))}
                      </div>
                    </article>
                  ))
                ) : (
                  <p className="empty-state">No translation variants yet.</p>
                )}
              </>
            )}
          </div>
        </div>
      </section>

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
