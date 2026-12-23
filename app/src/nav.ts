import type { CollectionId, NavTarget } from "./types";

export function titleFor(nav: NavTarget, collection?: CollectionId): string {
  if (nav.page === "settings") return "Settings";
  if (nav.page === "utility") {
    if (nav.view === "networks") return "Networks";
    if (nav.view === "torrents") return "Torrents";
    if (nav.view === "media") return "Media";
    return "Scheduler";
  }
  if (collection) return collection[0].toUpperCase() + collection.slice(1);
  if (nav.page === "library") {
    if (nav.filter === "all") return "Downloads";
    return nav.filter[0].toUpperCase() + nav.filter.slice(1);
  }
  return "Downloads";
}
