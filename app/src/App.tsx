import { useEffect, useMemo, useRef, useState } from "react";
import { call, inTauri, listenJobs, loadJobs, loadNetworks } from "./api";
import { NewDownload, type NewMode } from "./components/NewDownload";
import { Sidebar } from "./components/Sidebar";
import { inCollection, isActive, isMedia, isRunning, linkName, matchesLibrary } from "./format";
import { titleFor } from "./nav";
import { loadPrefs, loadSchedule, savePrefs, saveSchedule } from "./prefs";
import { reconcileSelection } from "./selection";
import type { CollectionId, InspectTab, Job, LibraryFilter, NavTarget, Network, Prefs, ScheduleState } from "./types";
import { InspectorPanel } from "./views/InspectorPanel";
import { Workspace } from "./Workspace";

function usableNetworks(networks: Network[]): Network[] {
  return networks.filter(
    (n) =>
      n.up &&
      !n.loopback &&
      n.addrs.some((a) => a.ip.includes(".") && !a.ip.startsWith("169.254.") && a.ip !== "0.0.0.0"),
  );
}

export default function App() {
  const [networks, setNetworks] = useState<Network[]>([]);
  const [selected, setSelected] = useState<string[]>([]);
  const [jobs, setJobs] = useState<Job[]>([]);
  const [nav, setNav] = useState<NavTarget>({ page: "library", filter: "all" });
  const [inspectorJobId, setInspectorJobId] = useState<string | null>(null);
  const [inspectorTab, setInspectorTab] = useState<InspectTab>("overview");
  const [inspectorWidth, setInspectorWidth] = useState(500);
  const [inspectorExpanded, setInspectorExpanded] = useState(false);
  const [query, setQuery] = useState("");
  const [showNew, setShowNew] = useState(false);
  const [newMode, setNewMode] = useState<NewMode>("url");
  const [prefs, setPrefs] = useState<Prefs>(() => loadPrefs(""));
  const [schedule, setSchedule] = useState<ScheduleState>(() => loadSchedule());
  const [error, setError] = useState<string | null>(null);
  const [history, setHistory] = useState<number[]>(() => Array.from({ length: 24 }, () => 0));
  const [ifaceHistory, setIfaceHistory] = useState<Record<string, number[]>>({});
  const searchRef = useRef<HTMLInputElement>(null);
  const pausedBySchedule = useRef<Set<string>>(new Set());
  const usable = useMemo(() => usableNetworks(networks), [networks]);
  const jobsRef = useRef(jobs);
  const usableRef = useRef(usable);
  const seenNetworks = useRef<Set<string>>(new Set());
  const networksSeeded = useRef(false);
  const selectedRef = useRef(selected);
  jobsRef.current = jobs;
  usableRef.current = usable;
  const liveJobs = jobs.filter((job) => isActive(job));
  const liveSpeed = liveJobs.reduce((sum, job) => sum + job.bps, 0);
  const activeJob = inspectorJobId ? jobs.find((job) => job.id === inspectorJobId) ?? null : null;

  async function refreshNetworks() {
    const list = await loadNetworks();
    setNetworks(list);
    const names = usableNetworks(list).map((n) => n.name);
    const next = reconcileSelection(
      selectedRef.current,
      names,
      seenNetworks.current,
      networksSeeded.current,
    );
    networksSeeded.current = next.seeded;
    selectedRef.current = next.selected;
    setSelected(next.selected);
  }

  useEffect(() => {
    if (!inTauri()) {
      setError("Open the Conflux desktop window to load live downloads.");
      return;
    }
    call<string>("default_download_dir")
      .then((dir) => {
        setPrefs((prev) => (prev.dest ? prev : { ...prev, dest: dir }));
      })
      .catch((e) => setError(String(e)));
    loadJobs()
      .then(setJobs)
      .catch((e) => setError(String(e)));
    refreshNetworks().catch((e) => setError(String(e)));
    const timer = window.setInterval(() => {
      refreshNetworks().catch(() => undefined);
    }, 2500);
    const unlisten = listenJobs(setJobs);
    const jobsTimer = window.setInterval(() => {
      loadJobs()
        .then(setJobs)
        .catch(() => undefined);
    }, 500);
    return () => {
      window.clearInterval(timer);
      window.clearInterval(jobsTimer);
      unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    const timer = window.setInterval(() => {
      const currentJobs = jobsRef.current.filter((job) => isActive(job));
      const combined = currentJobs.reduce((sum, job) => sum + job.bps, 0);
      setHistory((prev) => [...prev.slice(1), combined]);
      setIfaceHistory((prev) => {
        const next: Record<string, number[]> = { ...prev };
        for (const net of usableRef.current) {
          const bps = currentJobs.reduce((sum, job) => {
            const hit = job.iface.find(
              (iface) => iface.id === net.id || iface.name === net.display_name || iface.name === linkName(net),
            );
            return sum + (hit?.bps ?? 0);
          }, 0);
          const series = next[net.id] ?? Array.from({ length: 24 }, () => 0);
          next[net.id] = [...series.slice(1), bps];
        }
        return next;
      });
    }, 1000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    function fitInspector() {
      const sidebar = window.innerWidth < 1100 ? 188 : 216;
      const room = window.innerWidth - sidebar - 320;
      const cap = window.innerWidth >= 1600 ? 720 : 560;
      setInspectorWidth((width) => Math.max(320, Math.min(width, Math.max(320, room), cap)));
    }
    fitInspector();
    window.addEventListener("resize", fitInspector);
    return () => window.removeEventListener("resize", fitInspector);
  }, []);

  useEffect(() => {
    savePrefs(prefs);
  }, [prefs]);

  useEffect(() => {
    saveSchedule(schedule);
  }, [schedule]);

  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "f") {
        event.preventDefault();
        searchRef.current?.focus();
      } else if (event.key === "Escape") {
        if (showNew) setShowNew(false);
        else if (inspectorJobId) setInspectorJobId(null);
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [showNew, inspectorJobId]);

  useEffect(() => {
    if (!schedule.master || !inTauri()) return;
    const timer = window.setInterval(() => {
      const now = new Date();
      const day = (now.getDay() + 6) % 7;
      const mode = schedule.matrix[day]?.[now.getHours()] ?? 0;
      if (mode === 2) {
        for (const job of jobs) {
          if (isRunning(job)) {
            pausedBySchedule.current.add(job.id);
            call("pause_job", { id: job.id }).catch(() => undefined);
          }
        }
      } else if (mode === 0) {
        for (const id of pausedBySchedule.current) {
          call("resume_job", { id }).catch(() => undefined);
        }
        pausedBySchedule.current.clear();
      }
    }, 15000);
    return () => window.clearInterval(timer);
  }, [schedule, jobs]);

  function toggle(name: string) {
    const prev = selectedRef.current;
    const next = prev.includes(name) ? prev.filter((n) => n !== name) : [...prev, name];
    selectedRef.current = next;
    setSelected(next);
  }

  async function pauseAll() {
    for (const job of jobs.filter(isRunning)) {
      await call("pause_job", { id: job.id }).catch((e) => setError(String(e)));
    }
  }

  function openInspector(id: string, tab: InspectTab = "overview") {
    setInspectorJobId(id);
    setInspectorTab(tab);
  }

  const counts = {
    all: jobs.length,
    active: jobs.filter((j) => isActive(j)).length,
    queued: jobs.filter((j) => j.state === "queued").length,
    paused: jobs.filter((j) => j.state === "paused" || j.state === "cancelled").length,
    completed: jobs.filter((j) => j.state === "completed").length,
    failed: jobs.filter((j) => j.state === "failed").length,
    torrents: jobs.filter((j) => j.kind === "torrent").length,
  };

  const libraryFilter: LibraryFilter = nav.page === "library" ? nav.filter : "all";
  const collection: CollectionId | undefined = nav.page === "library" ? nav.collection : undefined;

  const visible = jobs.filter((job) => {
    if (nav.page === "utility" && nav.view === "torrents" && job.kind !== "torrent") return false;
    if (nav.page === "utility" && nav.view === "media" && !isMedia(job)) return false;
    if (collection && !inCollection(job, collection)) return false;
    if (nav.page === "library" && !collection && !matchesLibrary(job, libraryFilter)) return false;
    const hay = `${job.filename ?? ""} ${job.url}`.toLowerCase();
    return hay.includes(query.trim().toLowerCase());
  });

  const ifaceTotals = usable.map((net) => {
    const parts = liveJobs
      .map((job) => job.iface.find((iface) => iface.id === net.id || iface.name === net.display_name))
      .filter(Boolean);
    const bps = parts.reduce((sum, iface) => sum + (iface?.bps ?? 0), 0);
    const workers = parts.reduce((sum, iface) => sum + (iface?.connections ?? 0), 0);
    return { net, bps, workers, share: liveSpeed > 0 ? (bps / liveSpeed) * 100 : 0 };
  });

  const showInspector = Boolean(
    activeJob &&
      (nav.page === "library" ||
        (nav.page === "utility" && (nav.view === "torrents" || nav.view === "media"))),
  );

  return (
    <div className="app">
      <Sidebar
        nav={nav}
        counts={counts}
        collection={collection}
        ifaceCount={usable.length}
        liveSpeed={liveSpeed}
        history={history}
        onNav={(next) => {
          setNav(next);
          if (next.page === "settings" || (next.page === "utility" && (next.view === "networks" || next.view === "schedule"))) {
            setInspectorExpanded(false);
          }
        }}
      />

      <div className="workspace-split">
        {!(showInspector && inspectorExpanded) && (
          <div className="main">
            <Workspace
              nav={nav}
              jobs={visible}
              usable={usable}
              selected={selected}
              prefs={prefs}
              schedule={schedule}
              query={query}
              searchRef={searchRef}
              title={titleFor(nav, collection)}
              ifaceTotals={ifaceTotals}
              history={history}
              ifaceHistory={ifaceHistory}
              liveSpeed={liveSpeed}
              torrentMode={nav.page === "utility" && nav.view === "torrents"}
              showNetStrip={nav.page === "library" || (nav.page === "utility" && nav.view === "torrents")}
              selectedJobId={showInspector ? inspectorJobId : null}
              onQuery={setQuery}
              onNew={() => {
                setNewMode(nav.page === "utility" && nav.view === "torrents" ? "torrent" : "url");
                setShowNew(true);
              }}
              onPauseAll={pauseAll}
              onToggle={toggle}
              onProbe={() => refreshNetworks().catch((e) => setError(String(e)))}
              onSchedule={setSchedule}
              onPrefs={setPrefs}
              onBrowse={async () => {
                try {
                  const picked = await call<string | null>("choose_folder");
                  if (picked) setPrefs((prev) => ({ ...prev, dest: picked }));
                } catch (e) {
                  setError(String(e));
                }
              }}
              onInspect={openInspector}
            />
          </div>
        )}

        {showInspector && activeJob && (
          <InspectorPanel
            job={activeJob}
            tab={inspectorTab}
            networks={usable}
            monochrome={prefs.monochromeMap}
            width={inspectorWidth}
            expanded={inspectorExpanded}
            onResize={setInspectorWidth}
            onToggleExpand={() => setInspectorExpanded((v) => !v)}
            onTab={setInspectorTab}
            onClose={() => {
              setInspectorJobId(null);
              setInspectorExpanded(false);
            }}
          />
        )}
      </div>

      {showNew && (
        <NewDownload
          mode={newMode}
          onMode={setNewMode}
          prefs={prefs}
          networks={usable}
          selected={selected}
          onClose={() => setShowNew(false)}
          onStarted={(id) => {
            setShowNew(false);
            openInspector(id, "overview");
          }}
        />
      )}
      {error && <div className="toast err">{error}</div>}
    </div>
  );
}
