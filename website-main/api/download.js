// /download/<target> (rewritten here by vercel.json): a redirect to that file of the newest release on GitHub.
// Links like https://<site>/download/windows never change and always give the latest version.

import { latestRelease, findAsset, targetFor, TARGETS, RELEASES_PAGE } from "./_release.js";

function redirect(location, cache) {
  return new Response(null, { status: 302, headers: { Location: location, "Cache-Control": cache } });
}

export async function GET(request) {
  const url = new URL(request.url);
  let id = (url.searchParams.get("target") ?? "").toLowerCase().slice(0, 64);
  const auto = id === "" || id === "auto" || id === "latest";

  if (auto) {
    id = targetFor(request.headers.get("user-agent"));
    // A phone or something unknown: the page that lists every system.
    if (!id) return redirect("/download", "private, no-store");
  } else if (!Object.hasOwn(TARGETS, id)) {
    return redirect("/download", "public, max-age=0, s-maxage=86400");
  }

  const asset = findAsset(await latestRelease(), id);
  if (!asset) return redirect(RELEASES_PAGE, "public, max-age=0, s-maxage=60");

  // The answer for a named file is the same for everyone: Vercel's CDN keeps it for five minutes.
  const cache = auto ? "private, no-store" : "public, max-age=0, s-maxage=300, stale-while-revalidate=3600";
  return redirect(asset.url, cache);
}
