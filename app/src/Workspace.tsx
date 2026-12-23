import type { RefObject } from "react";
import type { InspectTab, Job, NavTarget, Network, Prefs, ScheduleState } from "./types";
import { LibraryPage } from "./views/LibraryPage";
import { NetworksPage } from "./views/NetworksPage";
import { SchedulePage } from "./views/SchedulePage";
import { SettingsPage } from "./views/SettingsPage";

export function Workspace({
  nav,
  jobs,
  usable,
  selected,
  prefs,
  schedule,
  query,
  searchRef,
  title,
  ifaceTotals,
  history,
  ifaceHistory,
  liveSpeed,
  torrentMode,
  showNetStrip,
  selectedJobId,
  onQuery,
  onNew,
  onPauseAll,
  onToggle,
  onProbe,
  onSchedule,
  onPrefs,
  onBrowse,
  onInspect,
}: {
  nav: NavTarget;
  jobs: Job[];
  usable: Network[];
  selected: string[];
  prefs: Prefs;
  schedule: ScheduleState;
  query: string;
  searchRef: RefObject<HTMLInputElement | null>;
  title: string;
  ifaceTotals: { net: Network; bps: number; workers: number; share: number }[];
  history: number[];
  ifaceHistory: Record<string, number[]>;
  liveSpeed: number;
  torrentMode: boolean;
  showNetStrip: boolean;
  selectedJobId: string | null;
  onQuery: (value: string) => void;
  onNew: () => void;
  onPauseAll: () => void;
  onToggle: (name: string) => void;
  onProbe: () => void;
  onSchedule: (next: ScheduleState) => void;
  onPrefs: (next: Prefs) => void;
  onBrowse: () => void;
  onInspect: (id: string, tab?: InspectTab) => void;
}) {
  if (nav.page === "utility" && nav.view === "networks") {
    return (
      <NetworksPage
        usable={usable}
        selected={selected}
        totals={ifaceTotals}
        liveSpeed={liveSpeed}
        history={history}
        ifaceHistory={ifaceHistory}
        onToggle={onToggle}
        onProbe={onProbe}
      />
    );
  }

  if (nav.page === "utility" && nav.view === "schedule") {
    return <SchedulePage schedule={schedule} onChange={onSchedule} />;
  }

  if (nav.page === "settings") {
    return <SettingsPage prefs={prefs} onChange={onPrefs} onBrowse={onBrowse} />;
  }

  return (
    <LibraryPage
      title={title}
      query={query}
      searchRef={searchRef}
      onQuery={onQuery}
      jobs={jobs}
      usable={usable}
      ifaceTotals={ifaceTotals}
      history={history}
      liveSpeed={liveSpeed}
      showNetStrip={showNetStrip}
      torrentMode={torrentMode}
      monochrome={prefs.monochromeMap}
      selectedJobId={selectedJobId}
      onNew={onNew}
      onPauseAll={onPauseAll}
      onInspect={onInspect}
    />
  );
}
