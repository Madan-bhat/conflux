import type { HourMode, Prefs, ScheduleState } from "./types";

export const PREFS_KEY = "conflux.prefs";
export const SCHEDULE_KEY = "conflux.schedule";

export function defaultMatrix(): HourMode[][] {
  return Array.from({ length: 7 }, () => Array.from({ length: 24 }, () => 0 as HourMode));
}

export function defaultSchedule(): ScheduleState {
  return { master: false, matrix: defaultMatrix(), rules: [] };
}

export function loadPrefs(dest: string): Prefs {
  try {
    const raw = localStorage.getItem(PREFS_KEY);
    if (raw) {
      return {
        dest,
        connections: 16,
        allowMetered: true,
        monochromeMap: true,
        ...JSON.parse(raw),
      };
    }
  } catch {
    /* ignore */
  }
  return { dest, connections: 16, allowMetered: true, monochromeMap: true };
}

export function loadSchedule(): ScheduleState {
  try {
    const raw = localStorage.getItem(SCHEDULE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as ScheduleState;
      if (parsed.matrix?.length === 7) return parsed;
    }
  } catch {
    /* ignore */
  }
  return defaultSchedule();
}

export function savePrefs(prefs: Prefs) {
  localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
}

export function saveSchedule(schedule: ScheduleState) {
  localStorage.setItem(SCHEDULE_KEY, JSON.stringify(schedule));
}
