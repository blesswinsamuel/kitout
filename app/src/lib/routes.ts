const viewIds = [
  "overview",
  "changes",
  "repo",
  "files",
  "packages",
  "nix",
  "agents",
  "secrets",
  "backups",
  "doctor",
  "machines",
  "settings",
] as const;

export type View = (typeof viewIds)[number];

export const views: readonly View[] = viewIds;

/** Reads the view from a location hash, falling back to the overview. */
export function parseView(hash: string): View {
  const id = hash.replace(/^#/, "");
  return (viewIds as readonly string[]).includes(id) ? (id as View) : "overview";
}
