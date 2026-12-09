// /api/release: the newest release's version, date and files, for the pages to show sizes and names.

import { latestRelease, findAsset, TARGETS, RELEASES_PAGE } from "./_release.js";

export async function GET() {
  const release = await latestRelease();
  if (!release) {
    return Response.json(
      { error: "GitHub could not be reached", releases: RELEASES_PAGE },
      { status: 503, headers: { "Cache-Control": "public, max-age=0, s-maxage=30" } },
    );
  }
  const files = {};
  for (const id of Object.keys(TARGETS)) {
    const a = findAsset(release, id);
    if (a) files[id] = { name: a.name, size: a.size };
  }
  return Response.json(
    {
      version: release.version,
      tag: release.tag,
      name: release.name,
      published: release.published,
      notes: release.url,
      files,
    },
    { headers: { "Cache-Control": "public, max-age=60, s-maxage=300, stale-while-revalidate=3600" } },
  );
}
