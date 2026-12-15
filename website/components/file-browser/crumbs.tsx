import { Button } from "@cloudflare/kumo/components/button";
import { Text } from "@cloudflare/kumo/components/text";

type PathCrumb = { name: string; path: string };

export function pathCrumbs(path: string, boundary?: string): PathCrumb[] {
  if (!path || path === ".") return [];
  if (boundary && (path === boundary || path.startsWith(`${boundary}/`))) {
    const rest = path.slice(boundary.length).split("/").filter(Boolean);
    const crumbs: PathCrumb[] = [{ name: boundary, path: boundary }];
    let acc = boundary;
    for (const part of rest) {
      acc = `${acc}/${part}`;
      crumbs.push({ name: part, path: acc });
    }
    return crumbs;
  }
  const rooted = path.startsWith("/");
  const parts = path.split("/").filter(Boolean);
  const crumbs: PathCrumb[] = rooted ? [{ name: "/", path: "/" }] : [];
  let acc = "";
  for (const part of parts) {
    acc = rooted ? `${acc}/${part}` : acc ? `${acc}/${part}` : part;
    crumbs.push({ name: part, path: acc });
  }
  return crumbs;
}

export function visibleCrumbs(crumbs: PathCrumb[]): (PathCrumb | "gap")[] {
  if (crumbs.length <= 4) return crumbs;
  const first = crumbs[0];
  const prev = crumbs[crumbs.length - 2];
  const last = crumbs[crumbs.length - 1];
  if (!first || !prev || !last) return crumbs;
  return [first, "gap", prev, last];
}

export function CrumbNav({
  crumbs,
  onOpen,
}: {
  crumbs: (PathCrumb | "gap")[];
  onOpen: (path: string) => void;
}) {
  if (crumbs.length === 0) return null;
  const last = crumbs.length - 1;
  return (
    <nav
      aria-label={crumbs
        .filter((crumb): crumb is PathCrumb => crumb !== "gap")
        .map((crumb) => crumb.name)
        .join(" / ")}
      className="flex min-w-0 flex-wrap items-center gap-0.5 rounded-lg bg-kumo-tint px-1"
    >
      {crumbs.map((crumb, index) => {
        if (crumb === "gap") {
          return (
            <Text key={`gap-${index}`} variant="secondary">
              …
            </Text>
          );
        }
        if (index === last) {
          return <Text key={crumb.path}>{crumb.name}</Text>;
        }
        return (
          <Button
            key={crumb.path}
            size="sm"
            type="button"
            variant="ghost"
            onClick={() => onOpen(crumb.path)}
          >
            {crumb.name}
          </Button>
        );
      })}
    </nav>
  );
}
