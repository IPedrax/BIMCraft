// Picks the download that suits this computer, and fills in the newest release's version and file sizes.
// Without it every page still works: each link goes to /download/<file>, which redirects to the newest file on GitHub.
(() => {
  "use strict";

  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));

  const LINUX = {
    appimage: { label: "AppImage", arches: ["x86_64", "aarch64"], note: "Any distribution · nothing to install" },
    flatpak: { label: "Flatpak", arches: ["x86_64", "aarch64"], note: "Any distribution · sandboxed" },
    deb: { label: ".deb", arches: ["x86_64", "aarch64", "riscv64"], note: "Debian, Ubuntu, Mint" },
    rpm: { label: ".rpm", arches: ["x86_64", "aarch64", "riscv64"], note: "Fedora, RHEL, openSUSE" },
    arch: { label: "Arch package", arches: ["x86_64", "aarch64"], note: "Arch, Manjaro, EndeavourOS" },
    tar: { label: ".tar.gz", arches: ["x86_64", "aarch64", "riscv64"], note: "Any distribution · by hand" },
  };

  async function detect() {
    const ua = navigator.userAgent || "";
    const uad = navigator.userAgentData;
    const platform = (uad && uad.platform) || navigator.platform || "";
    const both = `${platform} ${ua}`;
    let mobile = /Android|iPhone|iPad|iPod|Mobile/i.test(ua) || Boolean(uad && uad.mobile);
    // iPadOS says it is a Mac; a Mac has no touch screen.
    if (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1) mobile = true;

    let os = "unknown";
    if (/Win/i.test(platform) || /Windows/i.test(ua)) os = "windows";
    else if (/Mac/i.test(platform) || /Mac OS X|Macintosh/.test(ua)) os = "macos";
    else if (/Linux|X11|CrOS/i.test(both)) os = "linux";
    if (mobile) os = "mobile";

    let arch = "x86_64";
    if (/aarch64|arm64|armv8/i.test(both)) arch = "aarch64";
    if (/riscv64/i.test(both)) arch = "riscv64";
    if (uad && uad.getHighEntropyValues) {
      try {
        const h = await uad.getHighEntropyValues(["architecture", "bitness"]);
        if (h.architecture === "arm") arch = "aarch64";
        else if (h.architecture === "x86") arch = "x86_64";
      } catch (_) {
        // Keep the guess from the User-Agent.
      }
    }

    let distro = null;
    if (/CrOS|Ubuntu|Debian|Mint|Pop!_OS|elementary|Zorin/i.test(ua)) distro = "deb";
    else if (/Fedora|Red Hat|CentOS|Rocky|Alma|openSUSE|SUSE/i.test(ua)) distro = "rpm";
    else if (/Arch Linux|Manjaro|EndeavourOS/i.test(ua)) distro = "arch";

    return { os, arch, distro };
  }

  function recommend(d) {
    if (d.os === "windows") {
      return {
        id: "windows",
        os: "Windows",
        icon: "windows",
        what: "Windows installer (.msi)",
        note: d.arch === "aarch64" ? "64-bit · runs on Arm through Windows' x64 emulation" : "Windows 10 and 11 · 64-bit",
      };
    }
    if (d.os === "macos") {
      return { id: "macos", os: "macOS", icon: "apple", what: "macOS app (.dmg)", note: "macOS 11 or later · Apple silicon and Intel" };
    }
    if (d.os === "linux") {
      let fmt = d.distro || "appimage";
      if (!LINUX[fmt].arches.includes(d.arch)) fmt = d.distro === "rpm" ? "rpm" : "deb";
      return {
        id: `linux-${d.arch}-${fmt}`,
        os: "Linux",
        icon: "linux",
        what: `Linux ${LINUX[fmt].label} · ${d.arch}`,
        note: `${LINUX[fmt].note} · glibc ${d.arch === "riscv64" ? "2.39" : "2.35"} or later`,
        arch: d.arch,
        fmt,
      };
    }
    return null;
  }

  const useIcon = (name) => `<svg class="icon" aria-hidden="true"><use href="/assets/icons.svg#i-${name}"></use></svg>`;

  function size(bytes) {
    if (!bytes) return "";
    return bytes >= 1e6 ? `${Math.round(bytes / 1e6)} MB` : `${Math.max(1, Math.round(bytes / 1e3))} KB`;
  }

  // The newest release, once per page.
  let releaseOnce = null;
  function release() {
    if (!releaseOnce) {
      releaseOnce = fetch("/api/release", { headers: { Accept: "application/json" } })
        .then((r) => (r.ok ? r.json() : null))
        .catch(() => null);
    }
    return releaseOnce;
  }

  function fillRelease(r) {
    if (!r) return;
    $$("[data-version]").forEach((el) => {
      el.textContent = `v${r.version}`;
    });
    $$("[data-released]").forEach((el) => {
      if (!r.published) return;
      const d = new Date(r.published);
      if (!isNaN(d)) el.textContent = d.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
    });
    $$("[data-notes]").forEach((el) => {
      if (r.notes) el.href = r.notes;
    });
    fillFiles(r);
  }

  function fillFiles(r) {
    if (!r) return;
    $$("[data-file]").forEach((row) => {
      const f = r.files[row.getAttribute("data-file")];
      const name = $(".fname", row);
      const sz = $(".size", row);
      if (name) name.textContent = f ? f.name : "";
      if (sz) sz.textContent = f ? size(f.size) : "";
    });
  }

  // Home: the big button says which system it downloads for.
  function heroButton(rec, r) {
    const btn = $("[data-hero-download]");
    if (!btn) return;
    const label = $(".t", btn);
    const icon = $("use", btn);
    const meta = $("[data-hero-meta]");
    if (!rec) {
      btn.href = "/download";
      if (label) label.textContent = "Get BIMCraft for your computer";
      if (meta) meta.textContent = "Windows · macOS · Linux · desktop only";
      return;
    }
    btn.href = `/download/${rec.id}`;
    if (label) label.textContent = `Download for ${rec.os}`;
    if (icon) icon.setAttribute("href", `/assets/icons.svg#i-${rec.icon}`);
    if (meta) {
      const f = r && r.files[rec.id];
      meta.textContent = [rec.what, f && size(f.size)].filter(Boolean).join(" · ");
    }
  }

  // Download page: the card on top, the detected system marked, Linux's architecture chosen.
  function downloadPage(rec, d, r) {
    const card = $("[data-recommend]");
    if (card) {
      if (rec) {
        card.hidden = false;
        $(".os-icon", card).innerHTML = useIcon(rec.icon);
        $("[data-rec-what]", card).textContent = rec.what;
        $("[data-rec-note]", card).textContent = rec.note;
        const a = $("a.btn-primary", card);
        a.href = `/download/${rec.id}`;
        const f = r && r.files[rec.id];
        $("[data-rec-size]", card).textContent = f ? `${size(f.size)} · ${f.name}` : "";
      } else {
        card.hidden = true;
      }
    }
    const mobile = $("[data-mobile]");
    if (mobile) mobile.hidden = d.os !== "mobile";

    if (rec) {
      const section = $(`#${rec.os === "macOS" ? "macos" : rec.os.toLowerCase()}`);
      if (section) section.classList.add("is-you");
    }

    const linux = $("#linux");
    if (linux) {
      const buttons = $$("[data-arch]", linux);
      const setArch = (arch) => {
        buttons.forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.arch === arch)));
        $$("[data-fmt]", linux).forEach((row) => {
          const fmt = row.dataset.fmt;
          const ok = LINUX[fmt].arches.includes(arch);
          row.classList.toggle("is-off", !ok);
          const id = `linux-${arch}-${fmt}`;
          row.setAttribute("data-file", id);
          const a = $("a.btn", row);
          if (a) a.href = `/download/${id}`;
          row.classList.toggle("is-pick", Boolean(rec && rec.id === id));
        });
        fillFiles(r);
      };
      buttons.forEach((b) => b.addEventListener("click", () => setArch(b.dataset.arch)));
      setArch(d.os === "linux" ? d.arch : "x86_64");
    }

    if (rec && rec.os !== "Linux") {
      const row = $(`[data-file="${rec.id}"]`);
      if (row) row.classList.add("is-pick");
    }

    // Copy buttons for the permanent links.
    $$("[data-copy]").forEach((b) => {
      b.addEventListener("click", async () => {
        const text = new URL(b.getAttribute("data-copy"), location.origin).href;
        try {
          await navigator.clipboard.writeText(text);
          const t = $(".t", b);
          if (t) {
            t.textContent = "Copied";
            setTimeout(() => (t.textContent = "Copy"), 1400);
          }
        } catch (_) {
          // No clipboard: the link is on the page to select by hand.
        }
      });
    });
    $$("[data-origin]").forEach((el) => {
      el.textContent = location.origin.replace(/^https?:\/\//, "");
    });
  }

  // The showcase video: loads when it comes near, plays (muted) while it's on screen, pauses when it leaves.
  function scrollVideos() {
    const videos = $$("video[data-autoplay]");
    if (!videos.length) return;
    const calm = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const load = (v) => {
      if (!v.src && v.dataset.src) {
        v.src = v.dataset.src;
        v.preload = "auto";
      }
    };
    if (!("IntersectionObserver" in window)) {
      videos.forEach(load);
      return;
    }
    const near = new IntersectionObserver(
      (entries) => entries.forEach((e) => e.isIntersecting && (load(e.target), near.unobserve(e.target))),
      { rootMargin: "400px 0px" },
    );
    const seen = new IntersectionObserver(
      (entries) =>
        entries.forEach((e) => {
          const v = e.target;
          if (e.isIntersecting && e.intersectionRatio >= 0.45) {
            load(v);
            if (!calm && !v.dataset.userPaused) v.play().catch(() => {});
          } else if (!v.paused) {
            v.dataset.autoPaused = "1";
            v.pause();
          }
        }),
      { threshold: [0, 0.45] },
    );
    videos.forEach((v) => {
      // A pause the visitor makes sticks; a pause from scrolling away doesn't.
      v.addEventListener("pause", () => {
        if (v.dataset.autoPaused) delete v.dataset.autoPaused;
        else v.dataset.userPaused = "1";
      });
      v.addEventListener("play", () => delete v.dataset.userPaused);
      near.observe(v);
      seen.observe(v);
    });
  }

  async function main() {
    scrollVideos();
    const [d, r] = await Promise.all([detect(), release()]);
    const rec = recommend(d);
    document.documentElement.dataset.os = d.os;
    heroButton(rec, r);
    downloadPage(rec, d, r);
    fillRelease(r);
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", main);
  else main();
})();
