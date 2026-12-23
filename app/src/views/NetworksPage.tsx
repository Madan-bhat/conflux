import { RefreshCw } from "lucide-react";
import { useState } from "react";
import { CHUNK_COLORS } from "../chunks/cells";
import { formatSpeed, ipv4, linkName, netTone, speedParts } from "../format";
import type { Network } from "../types";

export function NetworksPage({
  usable,
  selected,
  totals,
  liveSpeed,
  history,
  ifaceHistory,
  onToggle,
  onProbe,
}: {
  usable: Network[];
  selected: string[];
  totals: { net: Network; bps: number; workers: number; share: number }[];
  liveSpeed: number;
  history: number[];
  ifaceHistory: Record<string, number[]>;
  onToggle: (name: string) => void;
  onProbe: () => void;
}) {
  const rate = speedParts(liveSpeed);
  return (
    <section className="page">
      <header className="masthead">
        <div>
          <h1 className="page-title">Networks</h1>
          <div className="mast-sub muted">
            {usable.length} {usable.length === 1 ? "interface" : "interfaces"} connected · {formatSpeed(liveSpeed)} combined
          </div>
        </div>
        <div className="toolbar-right">
          <button type="button" className="btn btn-quiet" onClick={onProbe}>
            <RefreshCw size={14} strokeWidth={1.6} />
            Refresh
          </button>
        </div>
      </header>

      <div className="page-scroll content-pad">
        <div className="panel-card" style={{ marginBottom: 24 }}>
          <div className="panel-card-head" style={{ marginBottom: 14 }}>
            <div className="inline" style={{ gap: 14 }}>
              <span className="speed-lg">{rate.value} <span>{rate.unit}</span></span>
              <span className="muted">Combined throughput</span>
            </div>
            <div className="inline" style={{ gap: 14 }}>
              {usable.map((net) => (
                <span className="inline" style={{ fontSize: 12 }} key={net.id}>
                  <span className={`dot ${netTone(net)}`} />
                  <span className="muted">{linkName(net)}</span>
                </span>
              ))}
            </div>
          </div>
          <ThroughputChart history={history} ifaceHistory={ifaceHistory} usable={usable} />
        </div>

        <div className="section-head spread">
          <h2 className="section-title">Active interfaces</h2>
          <span className="muted" style={{ fontSize: 12 }}>Selected links are used for new downloads</span>
        </div>

        {usable.length === 0 && (
          <p className="muted" style={{ marginTop: 16 }}>No usable IPv4 interfaces are up.</p>
        )}

        <div className="iface-grid">
          {usable.map((net) => {
            const live = totals.find((row) => row.net.id === net.id);
            const on = selected.includes(net.name);
            const netRate = speedParts(live?.bps ?? 0);
            return (
              <div className="iface-card" key={net.id}>
                <div className="iface-head">
                  <div>
                    <div className="inline">
                      <span className={`dot ${netTone(net)}`} />
                      <b>{linkName(net)}</b>
                      <span className="mono faint">{net.name}</span>
                      {net.metered_hint && <span className="badge-warn">Metered</span>}
                    </div>
                    <div className="mono faint" style={{ fontSize: 11, marginTop: 4 }}>
                      {ipv4(net)} · {on ? "Selected" : "Idle"}
                    </div>
                  </div>
                  <button
                    type="button"
                    className={on ? "switch on" : "switch"}
                    role="switch"
                    aria-checked={on}
                    aria-label={`Use ${linkName(net)}`}
                    onClick={() => onToggle(net.name)}
                  >
                    <i />
                  </button>
                </div>
                <div className="iface-speed">
                  {netRate.value} <span>{netRate.unit}</span>
                </div>
                <div className="panel-card-head" style={{ marginBottom: 6 }}>
                  <span className="muted">{live?.workers ?? 0} {live?.workers === 1 ? "worker" : "workers"}</span>
                  <span className="mono faint">{(live?.share ?? 0).toFixed(0)}% share</span>
                </div>
                <div className="meter">
                  <i className={netTone(net)} style={{ width: `${live?.share ?? 0}%` }} />
                </div>
              </div>
            );
          })}
        </div>

        <p className="note" style={{ marginTop: 16 }}>
          Two links combine speed only when they reach the internet through separate paths, such as Wi-Fi plus a phone tether.
        </p>
      </div>
    </section>
  );
}

function ThroughputChart({
  history,
  ifaceHistory,
  usable,
}: {
  history: number[];
  ifaceHistory: Record<string, number[]>;
  usable: Network[];
}) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const width = 1040;
  const height = 220;
  const max = Math.max(...history, ...Object.values(ifaceHistory).flat(), 1);

  function coords(values: number[]): { x: number; y: number }[] {
    return values.map((v, i) => ({
      x: (i / Math.max(values.length - 1, 1)) * width,
      y: height - 16 - (v / max) * (height - 36),
    }));
  }

  function poly(values: number[]): string {
    return coords(values).map((p) => `${p.x},${p.y}`).join(" ");
  }

  const hoverX =
    hoverIdx !== null ? (hoverIdx / Math.max(history.length - 1, 1)) * width : null;

  return (
    <div style={{ position: "relative" }}>
      <svg
        className="chart"
        viewBox={`0 0 ${width} ${height}`}
        aria-label="Multi-network throughput chart"
        onMouseMove={(event) => {
          const rect = event.currentTarget.getBoundingClientRect();
          const ratio = Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width));
          setHoverIdx(Math.round(ratio * (history.length - 1)));
        }}
        onMouseLeave={() => setHoverIdx(null)}
      >
        <line x1="0" y1="30" x2={width} y2="30" stroke="#242426" />
        <line x1="0" y1="90" x2={width} y2="90" stroke="#242426" />
        <line x1="0" y1="150" x2={width} y2="150" stroke="#242426" />
        <line x1="0" y1="204" x2={width} y2="204" stroke="#2A2A2C" />
        <polyline
          fill="none"
          stroke="#F0EFEB"
          strokeWidth="1.75"
          strokeLinecap="round"
          strokeLinejoin="round"
          points={poly(history)}
        />
        {usable.map((net) => (
          <polyline
            key={net.id}
            fill="none"
            stroke={CHUNK_COLORS[netTone(net)]}
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
            points={poly(ifaceHistory[net.id] ?? history.map(() => 0))}
          />
        ))}
        {hoverX !== null && (
          <line x1={hoverX} y1="16" x2={hoverX} y2="204" stroke="#77777E" strokeDasharray="3,3" />
        )}
      </svg>
      {hoverIdx !== null && (
        <div className="chart-readout mono">
          <span>Aggregate {formatSpeed(history[hoverIdx] ?? 0)}</span>
          {usable.map((net) => (
            <span className="inline" key={net.id}>
              <span className={`dot ${netTone(net)}`} />
              {linkName(net)} {formatSpeed(ifaceHistory[net.id]?.[hoverIdx] ?? 0)}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}
