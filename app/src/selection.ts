/** Keep a manual network choice across interface refreshes.
 * Newly appeared interfaces are selected once. A network the user turned off stays off.
 */
export function reconcileSelection(
  prev: string[],
  names: string[],
  seen: Set<string>,
  seeded: boolean,
): { selected: string[]; seeded: boolean } {
  if (!seeded) {
    for (const name of names) seen.add(name);
    return { selected: names, seeded: names.length > 0 };
  }
  const kept = prev.filter((name) => names.includes(name));
  const fresh = names.filter((name) => !seen.has(name));
  for (const name of names) seen.add(name);
  return { selected: [...kept, ...fresh], seeded: true };
}
