import { ChevronRight, Folder, X } from "lucide-react";
import { FormEvent, useEffect, useState } from "react";
import { call } from "../api";
import { guessName, ipv4, linkName, netTone } from "../format";
import type { Job, Network, Prefs } from "../types";

const UBUNTU_ISO =
  "https://releases.ubuntu.com/26.04.1/ubuntu-26.04.1-desktop-amd64.iso";
const UBUNTU_SHA =
  "601e30fbf5d97759367c632e2c33630665039b7e2158fd068403da3ccf1bda1f";

export type NewMode = "url" | "torrent" | "batch";

export function NewDownload({
  mode,
  onMode,
  prefs,
  networks,
  selected,
  onClose,
  onStarted,
}: {
  mode: NewMode;
  onMode: (mode: NewMode) => void;
  prefs: Prefs;
  networks: Network[];
  selected: string[];
  onClose: () => void;
  onStarted: (id: string) => void;
}) {
  const [url, setUrl] = useState("");
  const [torrentFile, setTorrentFile] = useState("");
  const [dest, setDest] = useState(prefs.dest);
  const [filename, setFilename] = useState("");
  const [connections, setConnections] = useState(prefs.connections);
  const [sha256, setSha256] = useState("");
  const [allowMetered, setAllowMetered] = useState(prefs.allowMetered);
  const [picked, setPicked] = useState(selected);
  const [advanced, setAdvanced] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setPicked((prev) => {
      const names = new Set(networks.map((net) => net.name));
      const kept = prev.filter((name) => names.has(name));
      return kept.length === prev.length ? prev : kept;
    });
  }, [networks]);

  function toggleNetwork(name: string) {
    setPicked((prev) => (prev.includes(name) ? prev.filter((item) => item !== name) : [...prev, name]));
  }

  useEffect(() => {
    const name = guessName(torrentFile || url);
    if (name && !filename) setFilename(name);
  }, [url, torrentFile, filename]);

  async function paste() {
    try {
      const text = await navigator.clipboard.readText();
      if (text) {
        setUrl(text.trim());
        setTorrentFile("");
      }
    } catch {
      setError("Clipboard access was blocked.");
    }
  }

  async function chooseFolder() {
    const pickedDir = await call<string | null>("choose_folder");
    if (pickedDir) setDest(pickedDir);
  }

  async function chooseTorrent() {
    const pickedFile = await call<string | null>("choose_torrent");
    if (pickedFile) {
      setTorrentFile(pickedFile);
      setUrl(pickedFile);
      onMode("torrent");
    }
  }

  async function startOne(source: string) {
    return call<Job>("start_download", {
      args: {
        url: source,
        dest_dir: dest,
        filename: filename || null,
        connections,
        interfaces: picked,
        allow_metered: allowMetered,
        sha256: sha256 || null,
      },
    });
  }

  async function onStart(event: FormEvent) {
    event.preventDefault();
    setError(null);
    const sources =
      mode === "batch"
        ? url
            .split(/\n+/)
            .map((line) => line.trim())
            .filter(Boolean)
        : [torrentFile || url];
    if (!sources[0]) {
      setError("Paste a URL or magnet link, or choose a .torrent file.");
      return;
    }
    if (picked.length === 0) {
      setError("Select at least one network.");
      return;
    }
    setBusy(true);
    try {
      let last: Job | null = null;
      for (const source of sources) {
        last = await startOne(source);
      }
      if (last) onStarted(last.id);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  const source = torrentFile || url;

  return (
    <div className="modal-back" onClick={onClose}>
      <form className="modal" onClick={(e) => e.stopPropagation()} onSubmit={onStart}>
        <header className="modal-head">
          <h2 className="modal-title">New download</h2>
          <div className="inline">
            <div className="mode-switch" role="tablist">
              {(
                [
                  ["url", "URL"],
                  ["torrent", "Torrent"],
                  ["batch", "Batch"],
                ] as const
              ).map(([id, label]) => (
                <button key={id} type="button" className={mode === id ? "on" : ""} onClick={() => onMode(id)}>
                  {label}
                </button>
              ))}
            </div>
            <button type="button" className="icon-btn" aria-label="Close dialog" onClick={onClose}>
              <X size={15} strokeWidth={1.6} />
            </button>
          </div>
        </header>

        <div className="modal-body">
          <div>
            <label className="field-label" htmlFor="dl-url">
              {mode === "batch" ? "Source URLs" : mode === "torrent" ? "Magnet link or .torrent file" : "Source URL"}
            </label>
            <div className="inline" style={{ marginTop: 8 }}>
              {mode === "batch" ? (
                <textarea
                  id="dl-url"
                  className="input"
                  value={url}
                  onChange={(e) => setUrl(e.target.value)}
                  placeholder="One URL per line"
                />
              ) : (
                <input
                  id="dl-url"
                  className="input input-lg"
                  autoFocus
                  value={url}
                  onChange={(e) => {
                    setUrl(e.target.value);
                    setTorrentFile("");
                  }}
                  placeholder={mode === "torrent" ? "magnet:?xt=..." : "https://example.com/file.iso"}
                  spellCheck={false}
                />
              )}
              {mode === "torrent" ? (
                <button type="button" className="btn btn-quiet btn-lg" onClick={chooseTorrent}>
                  Choose .torrent
                </button>
              ) : (
                <button type="button" className="btn btn-quiet btn-lg" onClick={paste}>
                  Paste
                </button>
              )}
            </div>
          </div>

          {source && mode !== "batch" && (
            <div>
              <label className="field-label" htmlFor="dl-name">Save as</label>
              <input
                id="dl-name"
                className="input input-lg"
                style={{ marginTop: 8 }}
                value={filename}
                onChange={(e) => setFilename(e.target.value)}
                placeholder="Filename"
              />
            </div>
          )}

          <div>
            <span className="field-label">Destination folder</span>
            <div className="inline" style={{ marginTop: 8 }}>
              <div className="path-box input-lg" style={{ flex: 1 }}>
                <Folder size={15} strokeWidth={1.6} />
                <span>{dest || "Choose a folder"}</span>
              </div>
              <button type="button" className="btn btn-quiet btn-lg" onClick={chooseFolder}>
                Browse…
              </button>
            </div>
          </div>

          <div>
            <div className="panel-card-head" style={{ marginBottom: 8 }}>
              <span className="field-label">Networks</span>
              <span className="mono faint">{picked.length} selected</span>
            </div>
            <div className="iface-pick">
              {networks.map((net) => (
                <label key={net.id}>
                  <span className="check">
                    <input
                      type="checkbox"
                      checked={picked.includes(net.name)}
                      onChange={() => toggleNetwork(net.name)}
                    />
                    <span className={`dot ${netTone(net)}`} />
                    <span style={{ fontWeight: 500 }}>{linkName(net)}</span>
                    {net.metered_hint && <span className="badge-warn">Metered</span>}
                  </span>
                  <span className="mono faint iface-pick-meta">{net.name} · {ipv4(net)}</span>
                </label>
              ))}
            </div>
          </div>

          <div>
            <button
              type="button"
              className="text-btn"
              style={{ padding: 0 }}
              onClick={() => setAdvanced((v) => !v)}
            >
              <ChevronRight size={14} className={advanced ? "chev open" : "chev"} />
              <span>Advanced options</span>
            </button>
            {advanced && (
              <div className="adv-grid">
                <label>
                  <div className="field-label">Workers</div>
                  <input
                    className="field"
                    style={{ marginTop: 6 }}
                    type="number"
                    min={1}
                    max={32}
                    value={connections}
                    onChange={(e) => setConnections(Number(e.target.value))}
                  />
                </label>
                <label className="check" style={{ alignSelf: "end", height: 36 }}>
                  <input
                    type="checkbox"
                    checked={allowMetered}
                    onChange={(e) => setAllowMetered(e.target.checked)}
                  />
                  <span>Allow phone tethering</span>
                </label>
                <label style={{ gridColumn: "1 / -1" }}>
                  <div className="field-label">Expected SHA-256</div>
                  <input
                    className="input"
                    style={{ marginTop: 6 }}
                    value={sha256}
                    onChange={(e) => setSha256(e.target.value)}
                    placeholder="Optional hex digest"
                    spellCheck={false}
                  />
                </label>
                <button
                  type="button"
                  className="text-btn"
                  style={{ justifySelf: "start", padding: 0 }}
                  onClick={() => {
                    setUrl(UBUNTU_ISO);
                    setSha256(UBUNTU_SHA);
                    setFilename("ubuntu-26.04.1-desktop-amd64-ui.iso");
                    onMode("url");
                  }}
                >
                  Fill Ubuntu ISO test URL
                </button>
              </div>
            )}
          </div>

          {error && <p className="error">{error}</p>}
        </div>

        <footer className="modal-foot">
          <button type="button" className="text-btn" onClick={onClose}>
            Cancel
          </button>
          <button className="btn btn-primary btn-lg" type="submit" disabled={busy}>
            {busy ? "Starting…" : "Start Download"}
          </button>
        </footer>
      </form>
    </div>
  );
}
