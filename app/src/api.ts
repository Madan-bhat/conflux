import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Job, Network } from "./types";

export function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!inTauri()) {
    throw new Error("Open the Conflux desktop window to reach the download engine.");
  }
  return invoke<T>(cmd, args);
}

export async function listenJobs(onJobs: (jobs: Job[]) => void): Promise<UnlistenFn> {
  if (!inTauri()) return () => undefined;
  return listen<Job[]>("jobs", (event) => onJobs(event.payload));
}

export async function loadNetworks(): Promise<Network[]> {
  if (!inTauri()) return [];
  return call<Network[]>("list_networks");
}

export async function loadJobs(): Promise<Job[]> {
  if (!inTauri()) return [];
  return call<Job[]>("list_jobs");
}
