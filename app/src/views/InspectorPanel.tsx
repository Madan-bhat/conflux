import { FolderOpen, Maximize2, Minimize2, Pause, Play, RotateCw, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { call } from "../api";
import { CHUNK_COLORS, countsFor, hexEnd, soleOwner, type CellInfo } from "../chunks/cells";
import { ChunkCanvas } from "../components/ChunkCanvas";
import { ChunkSphere } from "../components/ChunkSphere";
import { ChunkStrip } from "../components/ChunkStrip";
import { ModeSwitch } from "../components/ModeSwitch";
import {
  activeChunks,
  chunkTotal,
  etaShort,
  formatBytes,
  formatOffset,
  formatSpeed,
  ipv4,
  isActive,
  jobActiveTone,
  jobNetworks,
  jobPlace,
  jobTitle,
  linkName,
  netTone,
  percent,
  protocolOf,
  shortId,
  speedParts,
  stateLabel,
  timeLabel,
  verifiedChunks,
} from "../format";
import type { InspectTab, Job, Network, Segment } from "../types";

type LaneFilter = "all" | "verified" | "open";

function laneState(seg: Segment, live: boolean): "Verified" | "Active" | "Pending" {
  const [start, pos, end] = seg;
  if (end > start && pos >= end) return "Verified";
  if (live && pos > start && pos < end) return "Active";
  return "Pending";
}

function laneId(job: Job, index: number, start: number): string {
  if (job.kind === "torrent" && job.piece_length) {
    return `P-${Math.floor(start / job.piece_length)}`;
  }
  return `W-${String(index + 1).padStart(2, "0")}`;
}

export function InspectorPanel({
  job,
  tab,
  networks,
  monochrome,
  width,
  expanded,
  onResize,
  onToggleExpand,
  onTab,
  onClose,
}: {
  job: Job;
  tab: InspectTab;
  networks: Network[];
  monochrome: boolean;
  width: number;
  expanded: boolean;
  onResize: (nextWidth: number) => void;
  onToggleExpand: () => void;
  onTab: (tab: InspectTab) => void;
  onClose: () => void;
}) {
  const running = ["queued", "starting", "downloading", "finishing"].includes(job.state);
  const canResume = ["paused", "cancelled", "failed"].includes(job.state);
  const place = jobPlace(job);
  const rate = speedParts(job.bps);
  const activeHex = CHUNK_COLORS[jobActiveTone(job, networks)];

  const [localMono, setLocalMono] = useState(monochrome);
  const [density, setDensity] = useState<1024 | 4096 | 8192>(4096);
  const [chunkView, setChunkView] = useState<"sphere" | "map">("sphere");
  const [cell, setCell] = useState<CellInfo | null>(null);
  const [laneFilter, setLaneFilter] = useState<LaneFilter>("all");
  const [openLane, setOpenLane] = useState<number | null>(null);

  const assigned = job.interfaces.join("|");
  const available = networks.map((net) => net.name).join("|");
  const [picked, setPicked] = useState(
    job.interfaces.length ? job.interfaces : networks.map((net) => net.name),
  );
  const [netError, setNetError] = useState<string | null>(null);
  const [savingNets, setSavingNets] = useState(false);

  const dragging = useRef(false);

  useEffect(() => {
    setLocalMono(monochrome);
  }, [monochrome]);

  useEffect(() => {
    setPicked(job.interfaces.length ? job.interfaces : available.split("|").filter(Boolean));
    setNetError(null);
    setCell(null);
    setOpenLane(null);
  }, [job.id, assigned, available]);

  useEffect(() => {
    function onMove(event: MouseEvent) {
      if (!dragging.current) return;
      const cap = window.innerWidth >= 1600 ? 720 : 560;
      const next = Math.min(cap, Math.max(320, window.innerWidth - event.clientX));
      onResize(next);
    }
    function onUp() {
      dragging.current = false;
      document.body.style.cursor = "";
    }
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, [onResize]);

  async function act(cmd: string) {
    await call(cmd, { id: job.id }).catch((e) => window.alert(String(e)));
  }

  function toggleNetwork(name: string) {
    setPicked((prev) => (prev.includes(name) ? prev.filter((item) => item !== name) : [...prev, name]));
  }

  async function applyNetworks() {
    if (picked.length === 0) {
      setNetError("Select at least one network.");
      return;
    }
    setSavingNets(true);
    setNetError(null);
    try {
      await call("set_job_interfaces", { id: job.id, interfaces: picked });
    } catch (e) {
      setNetError(String(e));
    } finally {
      setSavingNets(false);
    }
  }

  const networksDirty =
    picked.slice().sort().join("|") !== job.interfaces.slice().sort().join("|");

  const owner = soleOwner(job);
  const ownerNet = owner
    ? networks.find((n) => n.id === owner.id || n.display_name === owner.name)
    : undefined;
  const ownerTone = ownerNet ? netTone(ownerNet) : "extra";
  const colorDone = useCallback(() => {
    if (!owner) return CHUNK_COLORS.done;
    return CHUNK_COLORS[ownerTone];
  }, [owner, ownerTone]);

  const counts = useMemo(() => countsFor(job, density), [job, density]);
  const total = job.total ?? 0;
  const segs = job.segments ?? [];
  const live = isActive(job);

  const laneRows = useMemo(() => {
    return segs
      .map((seg, index) => ({ seg, index, state: laneState(seg, live) }))
      .filter((row) => {
        if (laneFilter === "verified") return row.state === "Verified";
        if (laneFilter === "open") return row.state !== "Verified";
        return true;
      });
  }, [segs, live, laneFilter]);

  const totalBytes = job.iface.reduce((sum, iface) => sum + iface.bytes, 0) || job.downloaded;

  return (
    <aside
      className={expanded ? "inspector-panel expanded" : "inspector-panel"}
      style={expanded ? undefined : { width }}
      aria-label="Download inspector"
    >
      {!expanded && (
        <div
          className="inspector-resizer"
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize inspector"
          onMouseDown={() => {
            dragging.current = true;
            document.body.style.cursor = "col-resize";
          }}
        />
      )}

      <header className="inspector-head">
        <div className="inspector-title-wrap">
          <div className="inspector-kicker">Inspector</div>
          <div className="inspector-title" title={jobTitle(job)}>{jobTitle(job)}</div>
          <div className="inspector-sub">
            {stateLabel(job)} · {percent(job).toFixed(1)}% · ID {shortId(job.id)}
          </div>
        </div>
        <div className="inline">
          {running && (
            <button type="button" className="icon-btn" title="Pause" aria-label="Pause" onClick={() => act("pause_job")}>
              <Pause size={14} strokeWidth={1.6} />
            </button>
          )}
          {canResume && (
            <button type="button" className="icon-btn accent" title="Resume" aria-label="Resume" onClick={() => act("resume_job")}>
              {job.state === "failed" ? <RotateCw size={14} strokeWidth={1.6} /> : <Play size={14} strokeWidth={1.6} />}
            </button>
          )}
          <button
            type="button"
            className="icon-btn"
            title={`Reveal ${place}`}
            aria-label="Open folder"
            onClick={() => call("open_path", { path: job.path || job.dest_dir }).catch((e) => window.alert(String(e)))}
          >
            <FolderOpen size={14} strokeWidth={1.6} />
          </button>
          <button
            type="button"
            className="icon-btn"
            title={expanded ? "Dock to side" : "Expand inspector"}
            aria-label={expanded ? "Dock to side" : "Expand inspector"}
            onClick={onToggleExpand}
          >
            {expanded ? <Minimize2 size={14} strokeWidth={1.6} /> : <Maximize2 size={14} strokeWidth={1.6} />}
          </button>
          <button type="button" className="icon-btn" title="Close inspector" aria-label="Close inspector" onClick={onClose}>
            <X size={14} strokeWidth={1.6} />
          </button>
        </div>
      </header>

      <div className="inspector-tabs">
        <ModeSwitch
          value={tab}
          options={[
            { id: "overview", label: "Overview" },
            { id: "chunks", label: "Chunks" },
            { id: "connections", label: "Connections" },
            { id: "networks", label: "Networks" },
            { id: "logs", label: "Logs" },
          ]}
          onChange={onTab}
        />
      </div>

      <div className="inspector-body">
        {tab === "overview" && (
          <div className="inspector-stack">
            <div className="stat-grid three">
              <div className="stat-box">
                <div className="stat-label">Speed</div>
                <div className="stat-val mono">{rate.value} <span>{rate.unit}</span></div>
              </div>
              <div className="stat-box">
                <div className="stat-label">Progress</div>
                <div className="stat-val mono">{percent(job).toFixed(1)}%</div>
              </div>
              <div className="stat-box">
                <div className="stat-label">Remaining</div>
                <div className="stat-val mono">{etaShort(job)}</div>
              </div>
            </div>

            <div className="panel-card">
              <div className="panel-card-head">
                <span>Chunk progress</span>
                <button type="button" className="text-btn mono" onClick={() => onTab("chunks")}>
                  {verifiedChunks(job)} / {chunkTotal(job)} verified
                </button>
              </div>
              <ChunkStrip job={job} networks={networks} tall />
            </div>

            <div className="panel-card">
              <h3 className="card-heading">File & Origin</h3>
              <dl className="kv">
                <div><dt>Source</dt><dd title={job.url}>{job.url}</dd></div>
                <div><dt>Destination</dt><dd title={place}>{place}</dd></div>
                <div><dt>Protocol</dt><dd>{job.kind === "torrent" ? "BitTorrent" : protocolOf(job.url)}</dd></div>
                <div><dt>SHA-256</dt><dd>{job.file_sha256 ?? job.sha256 ?? "Not set"}</dd></div>
              </dl>
            </div>

            <div className="panel-card">
              <h3 className="card-heading">Transport</h3>
              <dl className="kv">
                <div><dt>Active {job.kind === "torrent" ? "peers" : "workers"}</dt><dd>{job.connections_live} / {job.connections}</dd></div>
                <div><dt>Live chunks</dt><dd>{activeChunks(job)}</dd></div>
                <div><dt>Networks</dt><dd title={jobNetworks(job, networks)}>{jobNetworks(job, networks)}</dd></div>
                <div><dt>Phone tethering</dt><dd>{job.allow_metered ? "Allowed" : "Blocked"}</dd></div>
              </dl>
            </div>

            {(running || canResume) && (
              <div className="inline" style={{ justifyContent: "flex-end" }}>
                <button type="button" className="btn btn-quiet" onClick={() => act("cancel_job")}>
                  Cancel download
                </button>
                {!running && (
                  <button
                    type="button"
                    className="btn btn-quiet err"
                    onClick={async () => {
                      await act("remove_job");
                      onClose();
                    }}
                  >
                    <Trash2 size={13} strokeWidth={1.6} /> Remove
                  </button>
                )}
              </div>
            )}
          </div>
        )}

        {tab === "chunks" && (
          <div className="inspector-stack">
            <div className="panel-card-head chunk-toolbar">
              <div className="inline">
                <ModeSwitch
                  value={chunkView}
                  options={[
                    { id: "sphere", label: "Sphere" },
                    { id: "map", label: "Map" },
                  ]}
                  onChange={setChunkView}
                />
                <ModeSwitch
                  value={String(density) as "1024" | "4096" | "8192"}
                  options={[
                    { id: "1024", label: "1024" },
                    { id: "4096", label: "4096" },
                    { id: "8192", label: "8192" },
                  ]}
                  onChange={(v) => setDensity(Number(v) as 1024 | 4096 | 8192)}
                />
              </div>
              <label className="inline mono-check">
                <input
                  type="checkbox"
                  checked={localMono}
                  onChange={(e) => setLocalMono(e.target.checked)}
                />
                <span className="muted">Monochrome</span>
              </label>
            </div>

            <div className={chunkView === "sphere" ? "inspector-matrix-wrap sphere" : "inspector-matrix-wrap"}>
              {chunkView === "sphere" ? (
                <ChunkSphere
                  job={job}
                  cells={density}
                  monochrome={localMono}
                  activeColor={activeHex}
                  colorDone={owner ? colorDone : undefined}
                  onInspect={setCell}
                />
              ) : (
                <ChunkCanvas
                  job={job}
                  cells={density}
                  monochrome={localMono}
                  activeColor={activeHex}
                  colorDone={owner ? colorDone : undefined}
                  onInspect={setCell}
                />
              )}
            </div>

            <div className="panel-card-head" style={{ marginBottom: 0 }}>
              <span className="mono faint">0x00000000 — {hexEnd(total)}</span>
              <span className="mono faint">{formatBytes(job.downloaded)}{total ? ` / ${formatBytes(total)}` : ""}</span>
            </div>

            <div className="matrix-legend">
              <span className="inline"><span className="swatch done" /> Downloaded ({counts.done})</span>
              <span className="inline"><span className="swatch active" /> Active ({counts.active})</span>
              <span className="inline"><span className="swatch pending" /> Pending ({counts.pending})</span>
              {counts.retry > 0 && (
                <span className="inline"><span className="swatch retry" /> Retrying ({counts.retry})</span>
              )}
            </div>

            {cell && (
              <div className="panel-card mono" style={{ fontSize: 12 }}>
                <div className="panel-card-head" style={{ marginBottom: 4 }}>
                  <span>Chunk #{String(cell.index).padStart(4, "0")}</span>
                  <span className="accent">{cell.state}</span>
                </div>
                <div className="muted">
                  {formatBytes(cell.start)} – {formatBytes(cell.end)} · {formatBytes(cell.written)} written
                </div>
              </div>
            )}
          </div>
        )}

        {tab === "connections" && (
          <div className="inspector-stack">
            <div className="panel-card-head">
              <span className="muted">
                {job.kind === "torrent"
                  ? `${job.connections_live} peers · ${(job.pieces_have ?? 0).toLocaleString()} / ${(job.pieces_total ?? 0).toLocaleString()} pieces`
                  : `${job.connections_live} active workers · ${segs.length} ranges`}
              </span>
              <ModeSwitch
                value={laneFilter}
                options={[
                  { id: "all", label: "All" },
                  { id: "verified", label: "Verified" },
                  { id: "open", label: "Open" },
                ]}
                onChange={setLaneFilter}
              />
            </div>

            {laneRows.length === 0 && <p className="muted">No ranges in this filter.</p>}

            <div className="lane-list">
              {laneRows.map(({ seg, index, state }) => {
                const [start, pos, end] = seg;
                const moving = state === "Active";
                return (
                  <div key={`${start}-${index}`} className="lane-item">
                    <button
                      type="button"
                      className="lane-row-compact"
                      onClick={() => setOpenLane(openLane === index ? null : index)}
                    >
                      <span className="mono">{laneId(job, index, start)}</span>
                      <span className="mono muted">{formatOffset(start)}–{formatOffset(end)}</span>
                      <div className="lane-track">
                        <i
                          className="span"
                          style={{
                            left: total ? `${(start / total) * 100}%` : 0,
                            width: total ? `${Math.max(((end - start) / total) * 100, 0.5)}%` : 0,
                          }}
                        />
                        <i
                          className={moving ? "fill live" : "fill"}
                          style={{
                            left: total ? `${(start / total) * 100}%` : 0,
                            width: total
                              ? `${Math.max(((Math.max(pos, start) - start) / total) * 100, state === "Pending" ? 0 : 0.35)}%`
                              : 0,
                          }}
                        />
                      </div>
                      <span className={moving ? "mono accent right" : "mono muted right"}>{state}</span>
                    </button>
                    {openLane === index && (
                      <div className="lane-detail mono">
                        <span>{formatBytes(Math.max(0, pos - start))} written</span>
                        <span>{formatBytes(Math.max(0, end - pos))} remaining</span>
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        )}

        {tab === "networks" && (
          <div className="inspector-stack">
            <div className="panel-card">
              <h3 className="card-heading">Assigned networks</h3>
              <div className="job-nets">
                {networks.map((net) => (
                  <label key={net.id}>
                    <span className="inline">
                      <input
                        type="checkbox"
                        checked={picked.includes(net.name)}
                        disabled={job.state === "completed" || savingNets}
                        onChange={() => toggleNetwork(net.name)}
                      />
                      <span className={`dot ${netTone(net)}`} />
                      <span>{linkName(net)}</span>
                      <span className="mono faint">{net.name}</span>
                    </span>
                    <span className="mono muted">{ipv4(net)}</span>
                  </label>
                ))}
                {networks.length === 0 && <p className="note">No usable network is connected.</p>}
              </div>
              {job.state !== "completed" && (
                <button
                  type="button"
                  className="btn btn-quiet"
                  style={{ marginTop: 12 }}
                  disabled={!networksDirty || savingNets}
                  onClick={applyNetworks}
                >
                  {savingNets
                    ? "Applying…"
                    : running
                      ? "Apply and restart on selected networks"
                      : "Use selected networks"}
                </button>
              )}
              <p className="note" style={{ marginTop: 10 }}>
                {job.kind === "torrent"
                  ? "Torrents bind to one selected network."
                  : "HTTP downloads split chunks across every selected network."}
              </p>
              {netError && <p className="error" style={{ marginTop: 6 }}>{netError}</p>}
            </div>

            <div className="panel-card">
              <h3 className="card-heading">Interface allocation</h3>
              {job.iface.length === 0 && (
                <p className="note">
                  {job.interfaces.length
                    ? `Assigned to ${jobNetworks(job, networks)}. Per-link bytes appear once chunks move.`
                    : "No network is assigned yet."}
                </p>
              )}
              {job.iface.map((iface) => {
                const share = totalBytes > 0 ? (iface.bytes / totalBytes) * 100 : 0;
                const net = networks.find((n) => n.id === iface.id || n.display_name === iface.name);
                const tone = net ? netTone(net) : "extra";
                return (
                  <div className="alloc-row" key={iface.id}>
                    <div className="panel-card-head" style={{ marginBottom: 6 }}>
                      <span className="inline">
                        <span className={`dot ${tone}`} />
                        <span>{iface.name}</span>
                      </span>
                      <span className="mono muted">
                        {formatBytes(iface.bytes)} · {share.toFixed(0)}% · {formatSpeed(iface.bps)}
                      </span>
                    </div>
                    <div className="meter"><i className={tone} style={{ width: `${share}%` }} /></div>
                  </div>
                );
              })}
            </div>

            <div className="panel-card">
              <div className="panel-card-head">
                <h3 className="card-heading" style={{ margin: 0 }}>Ownership map</h3>
                <span className="inline muted" style={{ fontSize: 11 }}>
                  <span className={`swatch ${owner ? ownerTone : "done"}`} />
                  {owner ? owner.name : "Written"}
                </span>
              </div>
              <div style={{ height: 150, marginTop: 10 }}>
                <ChunkCanvas
                  job={job}
                  cells={1024}
                  monochrome={!owner}
                  activeColor={activeHex}
                  colorDone={owner ? colorDone : undefined}
                />
              </div>
            </div>
          </div>
        )}

        {tab === "logs" && (
          <div className="inspector-stack">
            <div className="panel-card mono" style={{ fontSize: 12, display: "grid", gap: 8 }}>
              <div><span className="faint">{timeLabel(job.created_at)}</span> Download created</div>
              <div>
                <span className="faint">{stateLabel(job)}</span> {formatBytes(job.downloaded)} written · {formatSpeed(job.bps)}
              </div>
              {job.network_note && <div className="muted">{job.network_note}</div>}
              {job.error && <div className="err">{job.error}</div>}
              {job.file_sha256 && <div className="ok">SHA-256 verified: {job.file_sha256}</div>}
            </div>
            <pre className="log-pre">
{`source: ${job.url}
destination: ${place}
protocol: ${job.kind === "torrent" ? "BitTorrent" : protocolOf(job.url)}
interfaces: ${job.interfaces.join(", ") || "none"}
metered: ${job.allow_metered ? "allowed" : "blocked"}`}
            </pre>
          </div>
        )}
      </div>
    </aside>
  );
}
