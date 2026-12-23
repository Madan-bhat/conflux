import {
  Archive,
  Box,
  ChevronDown,
  File,
  FileText,
  Film,
  FolderOpen,
  Magnet,
  Music,
  PanelRightOpen,
  Pause,
  Play,
  Plus,
  RotateCw,
  Search,
} from "lucide-react";
import type { MouseEvent, RefObject } from "react";
import { useState } from "react";
import { call } from "../api";
import { CHUNK_COLORS } from "../chunks/cells";
import { ChunkCanvas } from "../components/ChunkCanvas";
import { ChunkStrip } from "../components/ChunkStrip";
import {
  activeChunks,
  chunkTotal,
  etaShort,
  formatBytes,
  formatSpeed,
  hostOf,
  inCollection,
  isRunning,
  jobActiveTone,
  jobNetworks,
  jobPlace,
  jobTitle,
  linkName,
  netTone,
  percent,
  speedParts,
  verifiedChunks,
} from "../format";
import type { InspectTab, Job, Network } from "../types";

function FileTypeIcon({ job }: { job: Job }) {
  if (job.kind === "torrent") return <Magnet size={16} strokeWidth={1.6} />;
  if (inCollection(job, "video")) return <Film size={16} strokeWidth={1.6} />;
  if (inCollection(job, "audio")) return <Music size={16} strokeWidth={1.6} />;
  if (inCollection(job, "archives")) return <Archive size={16} strokeWidth={1.6} />;
  if (inCollection(job, "software")) return <Box size={16} strokeWidth={1.6} />;
  if (inCollection(job, "documents")) return <FileText size={16} strokeWidth={1.6} />;
  return <File size={16} strokeWidth={1.6} />;
}

function MiniGraph({ values }: { values: number[] }) {
  const max = Math.max(...values, 1);
  const w = 160;
  const h = 32;
  const pts = values
    .map((v, i) => `${(i / Math.max(values.length - 1, 1)) * w},${h - 3 - (v / max) * (h - 6)}`)
    .join(" ");
  return (
    <svg className="net-spark" viewBox={`0 0 ${w} ${h}`} aria-hidden="true">
      <polyline fill="none" stroke="#FAFAFA" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" points={pts} />
    </svg>
  );
}

export function LibraryPage({
  title,
  query,
  searchRef,
  onQuery,
  jobs,
  usable,
  ifaceTotals,
  history,
  liveSpeed,
  showNetStrip,
  torrentMode,
  monochrome,
  selectedJobId,
  onNew,
  onPauseAll,
  onInspect,
}: {
  title: string;
  query: string;
  searchRef: RefObject<HTMLInputElement | null>;
  onQuery: (value: string) => void;
  jobs: Job[];
  usable: Network[];
  ifaceTotals: { net: Network; bps: number; workers: number; share: number }[];
  history: number[];
  liveSpeed: number;
  showNetStrip: boolean;
  torrentMode: boolean;
  monochrome: boolean;
  selectedJobId: string | null;
  onNew: () => void;
  onPauseAll: () => void;
  onInspect: (id: string, tab?: InspectTab) => void;
}) {
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [netOpen, setNetOpen] = useState(false);

  const open = jobs.filter((job) => job.state !== "completed");
  const done = jobs.filter((job) => job.state === "completed");
  const rate = speedParts(liveSpeed);
  const hasRunning = jobs.some(isRunning);

  return (
    <section className="page">
      <header className="masthead">
        <h1 className="page-title">{title}</h1>
        <div className="toolbar-right">
          <div className="search-wrap">
            <Search size={14} strokeWidth={1.6} />
            <input
              ref={searchRef}
              className="search"
              value={query}
              onChange={(e) => onQuery(e.target.value)}
              placeholder={torrentMode ? "Filter torrents..." : "Search downloads..."}
              aria-label="Search downloads"
            />
            <span className="kbd">⌘F</span>
          </div>
          <button type="button" className="btn btn-quiet" onClick={onPauseAll} disabled={!hasRunning}>
            <Pause size={14} strokeWidth={1.6} />
            Pause all
          </button>
          <button type="button" className="btn btn-primary" onClick={onNew}>
            <Plus size={14} strokeWidth={2} />
            {torrentMode ? "Add Magnet" : "New Download"}
          </button>
        </div>
      </header>

      <div className="page-scroll queue">
        {showNetStrip && (
          <section className="net-overview" aria-label="Network activity">
            <div className="net-overview-main">
              <div className="net-primary">
                <span className="muted" style={{ fontSize: 12 }}>Network Activity</span>
                <div className="net-speed mono">
                  {rate.value} <span>{rate.unit}</span>
                </div>
                <MiniGraph values={history} />
              </div>

              <div className="net-right">
                <div className="net-pills">
                  {ifaceTotals.length === 0 && (
                    <span className="muted" style={{ fontSize: 12 }}>No active network interfaces</span>
                  )}
                  {ifaceTotals.map(({ net, bps }) => (
                    <div className="net-pill" key={net.id}>
                      <span className={`dot ${netTone(net)}`} />
                      <span className="net-pill-name">{linkName(net)}</span>
                      <span className="mono muted">{formatSpeed(bps)}</span>
                    </div>
                  ))}
                </div>

                {ifaceTotals.length > 0 && (
                  <button
                    type="button"
                    className="text-btn net-toggle"
                    aria-expanded={netOpen}
                    onClick={() => setNetOpen((v) => !v)}
                  >
                    <span>Details</span>
                    <ChevronDown size={13} strokeWidth={1.6} className={netOpen ? "chev open" : "chev"} />
                  </button>
                )}
              </div>
            </div>

            {netOpen && ifaceTotals.length > 0 && (
              <div className="net-overview-details">
                {ifaceTotals.map(({ net, bps, workers, share }) => (
                  <div className="net-detail-row" key={net.id}>
                    <span className="inline">
                      <span className={`dot ${netTone(net)}`} />
                      <span>{linkName(net)}</span>
                      <span className="mono faint">{net.name}</span>
                    </span>
                    <span className="mono muted">
                      {workers} {workers === 1 ? "worker" : "workers"} · {share.toFixed(0)}% share · {formatSpeed(bps)}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </section>
        )}

        {jobs.length === 0 && (
          <div className="empty">
            <b>No downloads</b>
            <p className="muted">
              Paste a direct URL, a magnet link, or choose a .torrent file to start a multi-network transfer.
            </p>
            <button type="button" className="btn btn-primary" onClick={onNew}>
              <Plus size={14} strokeWidth={2} /> New Download
            </button>
          </div>
        )}

        {open.length > 0 && (
          <section className="queue-group">
            <div className="section-head">
              <h2 className="section-title">In progress</h2>
              <span className="section-count">{open.length}</span>
            </div>
            <div className="dl-list">
              {open.map((job) => (
                <DownloadRow
                  key={job.id}
                  job={job}
                  networks={usable}
                  monochrome={monochrome}
                  expanded={expandedId === job.id}
                  selected={selectedJobId === job.id}
                  onToggleExpand={() => setExpandedId((id) => (id === job.id ? null : job.id))}
                  onInspect={(tab) => onInspect(job.id, tab)}
                />
              ))}
            </div>
          </section>
        )}

        {done.length > 0 && (
          <section className="queue-group">
            <div className="section-head">
              <h2 className="section-title">Completed</h2>
              <span className="section-count">{done.length}</span>
            </div>
            <div className="dl-list">
              {done.map((job) => (
                <CompletedRow
                  key={job.id}
                  job={job}
                  networks={usable}
                  selected={selectedJobId === job.id}
                  onInspect={() => onInspect(job.id, "overview")}
                />
              ))}
            </div>
          </section>
        )}
      </div>
    </section>
  );
}

function DownloadRow({
  job,
  networks,
  monochrome,
  expanded,
  selected,
  onToggleExpand,
  onInspect,
}: {
  job: Job;
  networks: Network[];
  monochrome: boolean;
  expanded: boolean;
  selected: boolean;
  onToggleExpand: () => void;
  onInspect: (tab?: InspectTab) => void;
}) {
  const running = isRunning(job);
  const canResume = ["paused", "cancelled", "failed"].includes(job.state);
  const place = jobPlace(job);
  const tone = jobActiveTone(job, networks);
  const activeHex = CHUNK_COLORS[tone];

  async function act(event: MouseEvent, cmd: string) {
    event.stopPropagation();
    await call(cmd, { id: job.id }).catch(() => undefined);
  }

  return (
    <article className={`dl-card${expanded ? " expanded" : ""}${selected ? " selected" : ""}`}>
      <div className="dl-row" onClick={onToggleExpand}>
        <div className="dl-icon">
          <FileTypeIcon job={job} />
        </div>

        <div className="dl-main">
          <div className="dl-title-col">
            <div className="file-name">{jobTitle(job)}</div>
            <div className={job.state === "failed" ? "dl-sub err" : "dl-sub"} title={`${place} · ${jobNetworks(job, networks)}`}>
              {job.state === "failed"
                ? job.error || "Download failed"
                : `${hostOf(job.url)} · ${formatBytes(job.downloaded)}${job.total ? ` / ${formatBytes(job.total)}` : ""} · ${jobNetworks(job, networks)}`}
            </div>
          </div>

          <div className="dl-progress">
            <ChunkStrip job={job} networks={networks} />
          </div>

          <div className="dl-stats">
            <div className={job.state === "failed" ? "mono dl-stat-top err" : "mono dl-stat-top"}>
              {running && job.bps > 0 ? formatSpeed(job.bps) : etaShort(job)}
            </div>
            <div className="mono dl-stat-sub">
              {percent(job).toFixed(1)}%
              {running && job.bps > 0 ? ` · ${etaShort(job)}` : ""}
            </div>
          </div>

          <div className="dl-actions" onClick={(e) => e.stopPropagation()}>
            {running && (
              <button
                type="button"
                className="icon-btn"
                aria-label={`Pause ${jobTitle(job)}`}
                title="Pause"
                onClick={(e) => act(e, "pause_job")}
              >
                <Pause size={14} strokeWidth={1.6} />
              </button>
            )}
            {canResume && (
              <button
                type="button"
                className="icon-btn accent"
                aria-label={`Resume ${jobTitle(job)}`}
                title={job.state === "failed" ? "Retry" : "Resume"}
                onClick={(e) => act(e, "resume_job")}
              >
                {job.state === "failed" ? <RotateCw size={14} strokeWidth={1.6} /> : <Play size={14} strokeWidth={1.6} />}
              </button>
            )}
            <button
              type="button"
              className="icon-btn"
              aria-label={`Reveal ${jobTitle(job)} in folder`}
              title={`Open ${place}`}
              onClick={() => call("open_path", { path: job.path || job.dest_dir }).catch(() => undefined)}
            >
              <FolderOpen size={14} strokeWidth={1.6} />
            </button>
            <button
              type="button"
              className="icon-btn"
              aria-label={`Inspect ${jobTitle(job)}`}
              title="Open Inspector"
              onClick={() => onInspect("overview")}
            >
              <PanelRightOpen size={14} strokeWidth={1.6} />
            </button>
          </div>
        </div>
      </div>

      {expanded && (
        <div className="dl-expand">
          <div className="dl-expand-map">
            <ChunkCanvas
              job={job}
              cells={240}
              monochrome={monochrome}
              activeColor={activeHex}
              compact
              onInspect={() => onInspect("chunks")}
            />
          </div>
          <div className="dl-expand-meta">
            <div className="dl-expand-stats">
              <span>
                <strong className="mono">{job.connections_live}</strong>{" "}
                <span className="muted">active {job.kind === "torrent" ? "peers" : "workers"}</span>
              </span>
              <span>
                <strong className="mono">{verifiedChunks(job)} / {chunkTotal(job)}</strong>{" "}
                <span className="muted">chunks verified</span>
              </span>
              {activeChunks(job) > 0 && (
                <span>
                  <strong className="mono">{activeChunks(job)}</strong>{" "}
                  <span className="muted">moving</span>
                </span>
              )}
              {job.iface.map((iface) => {
                const net = networks.find((n) => n.id === iface.id || n.display_name === iface.name);
                return (
                  <span className="inline" key={iface.id}>
                    <span className={`dot ${net ? netTone(net) : "extra"}`} />
                    <span>{iface.name}</span>
                    <span className="mono muted">{formatSpeed(iface.bps)}</span>
                  </span>
                );
              })}
            </div>
            <div className="dl-expand-foot">
              <span className="mono muted dl-expand-path" title={place}>
                {place}
              </span>
              <div className="inline">
                <button type="button" className="text-btn" onClick={() => onInspect("networks")}>
                  Change networks
                </button>
                <button type="button" className="btn btn-quiet btn-sm" onClick={() => onInspect("chunks")}>
                  Open inspector
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </article>
  );
}

function CompletedRow({
  job,
  networks,
  selected,
  onInspect,
}: {
  job: Job;
  networks: Network[];
  selected: boolean;
  onInspect: () => void;
}) {
  const place = jobPlace(job);
  return (
    <article className={`dl-card compact${selected ? " selected" : ""}`}>
      <div className="dl-row compact" onClick={onInspect}>
        <div className="dl-icon">
          <FileTypeIcon job={job} />
        </div>
        <div className="dl-title-col">
          <div className="file-name">{jobTitle(job)}</div>
          <div className="dl-sub" title={place}>
            {hostOf(job.url)} · {formatBytes(job.total ?? job.downloaded)} · {jobNetworks(job, networks)}
            {job.file_sha256 ? " · Verified SHA-256" : ""}
          </div>
        </div>
        <div className="dl-actions always-soft" onClick={(e) => e.stopPropagation()}>
          <button
            type="button"
            className="icon-btn"
            aria-label="Reveal in folder"
            title={`Open ${place}`}
            onClick={() => call("open_path", { path: job.path || job.dest_dir }).catch(() => undefined)}
          >
            <FolderOpen size={14} strokeWidth={1.6} />
          </button>
          <button
            type="button"
            className="icon-btn"
            aria-label={`Inspect ${jobTitle(job)}`}
            title="Open Inspector"
            onClick={onInspect}
          >
            <PanelRightOpen size={14} strokeWidth={1.6} />
          </button>
        </div>
      </div>
    </article>
  );
}
