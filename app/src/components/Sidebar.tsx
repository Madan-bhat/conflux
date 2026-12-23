import {
  AlertCircle,
  Archive,
  ArrowDown,
  Box,
  CalendarClock,
  Check,
  ChevronRight,
  Clock,
  Download,
  FileText,
  Film,
  Magnet,
  Music,
  Network as NetworkIcon,
  Pause,
  PlaySquare,
  Settings,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useState } from "react";
import { speedParts } from "../format";
import type { CollectionId, LibraryFilter, NavTarget } from "../types";

function NavBtn({
  icon: Icon,
  label,
  count,
  on,
  fail,
  onClick,
}: {
  icon: LucideIcon;
  label: string;
  count?: number;
  on: boolean;
  fail?: boolean;
  onClick: () => void;
}) {
  return (
    <button type="button" className={on ? "nav-btn on" : "nav-btn"} onClick={onClick}>
      <span className="nav-item">
        <Icon size={15} strokeWidth={1.6} />
        <span>{label}</span>
      </span>
      {count !== undefined && count > 0 && (
        <span className={fail ? "nav-count fail" : "nav-count"}>{count}</span>
      )}
    </button>
  );
}

function Sparkline({ values }: { values: number[] }) {
  const max = Math.max(...values, 1);
  const points = values
    .map((v, i) => `${(i / Math.max(values.length - 1, 1)) * 72},${18 - (v / max) * 14}`)
    .join(" ");
  return (
    <svg width="72" height="20" viewBox="0 0 72 20" aria-hidden="true">
      <polyline fill="none" stroke="#FAFAFA" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" points={points} />
    </svg>
  );
}

export function Sidebar({
  nav,
  counts,
  collection,
  ifaceCount,
  liveSpeed,
  history,
  onNav,
}: {
  nav: NavTarget;
  counts: Record<string, number>;
  collection?: CollectionId;
  ifaceCount: number;
  liveSpeed: number;
  history: number[];
  onNav: (next: NavTarget) => void;
}) {
  const [collectionsOpen, setCollectionsOpen] = useState(Boolean(collection));
  const libraryOn = (filter: LibraryFilter) =>
    nav.page === "library" && nav.filter === filter && !nav.collection;
  const rate = speedParts(liveSpeed);

  return (
    <aside className="sidebar">
      <div className="sidebar-top">
        <div className="wordmark">
          <b>Conflux</b>
        </div>
        <nav className="nav" aria-label="Primary navigation">
          <div className="nav-group">
            <NavBtn icon={Download} label="All Downloads" count={counts.all} on={libraryOn("all")} onClick={() => onNav({ page: "library", filter: "all" })} />
            <NavBtn icon={ArrowDown} label="Active" count={counts.active} on={libraryOn("active")} onClick={() => onNav({ page: "library", filter: "active" })} />
            <NavBtn icon={Clock} label="Queued" count={counts.queued} on={libraryOn("queued")} onClick={() => onNav({ page: "library", filter: "queued" })} />
            <NavBtn icon={Pause} label="Paused" count={counts.paused} on={libraryOn("paused")} onClick={() => onNav({ page: "library", filter: "paused" })} />
            <NavBtn icon={Check} label="Completed" count={counts.completed} on={libraryOn("completed")} onClick={() => onNav({ page: "library", filter: "completed" })} />
            <NavBtn icon={AlertCircle} label="Failed" count={counts.failed} fail={counts.failed > 0} on={libraryOn("failed")} onClick={() => onNav({ page: "library", filter: "failed" })} />
          </div>

          <div className="nav-group">
            <button
              type="button"
              className="nav-collapse"
              aria-expanded={collectionsOpen}
              onClick={() => setCollectionsOpen((open) => !open)}
            >
              <span>Collections</span>
              <ChevronRight size={13} strokeWidth={1.6} className={collectionsOpen ? "chev open" : "chev"} />
            </button>
            {collectionsOpen && (
              <div className="nav-sub">
                <NavBtn icon={FileText} label="Documents" on={collection === "documents"} onClick={() => onNav({ page: "library", filter: "all", collection: "documents" })} />
                <NavBtn icon={Film} label="Video" on={collection === "video"} onClick={() => onNav({ page: "library", filter: "all", collection: "video" })} />
                <NavBtn icon={Music} label="Audio" on={collection === "audio"} onClick={() => onNav({ page: "library", filter: "all", collection: "audio" })} />
                <NavBtn icon={Archive} label="Archives" on={collection === "archives"} onClick={() => onNav({ page: "library", filter: "all", collection: "archives" })} />
                <NavBtn icon={Box} label="Software" on={collection === "software"} onClick={() => onNav({ page: "library", filter: "all", collection: "software" })} />
              </div>
            )}
          </div>

          <div className="nav-group">
            <h2>Tools</h2>
            <NavBtn icon={NetworkIcon} label="Networks" count={ifaceCount} on={nav.page === "utility" && nav.view === "networks"} onClick={() => onNav({ page: "utility", view: "networks" })} />
            <NavBtn icon={Magnet} label="Torrents" count={counts.torrents} on={nav.page === "utility" && nav.view === "torrents"} onClick={() => onNav({ page: "utility", view: "torrents" })} />
            <NavBtn icon={PlaySquare} label="Media" on={nav.page === "utility" && nav.view === "media"} onClick={() => onNav({ page: "utility", view: "media" })} />
            <NavBtn icon={CalendarClock} label="Scheduler" on={nav.page === "utility" && nav.view === "schedule"} onClick={() => onNav({ page: "utility", view: "schedule" })} />
          </div>
        </nav>
      </div>

      <div className="sidebar-foot">
        <div className="throughput">
          <div className="throughput-head">
            <span className="muted">Total speed</span>
            <span className="mono faint">{counts.active} active</span>
          </div>
          <div className="throughput-bottom">
            <span className="mono throughput-val">{rate.value} {rate.unit}</span>
            <Sparkline values={history} />
          </div>
        </div>
        <button
          type="button"
          className={nav.page === "settings" ? "nav-btn on" : "nav-btn"}
          onClick={() => onNav({ page: "settings" })}
        >
          <span className="nav-item">
            <Settings size={15} strokeWidth={1.6} />
            <span>Settings</span>
          </span>
        </button>
      </div>
    </aside>
  );
}
