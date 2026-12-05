// Points every download at the newest GitHub release and fills in its version and sizes.
// The links work without this script's API call: /releases/latest/download/<file> always
// redirects to the newest release. The API call only adds the version, sizes and notes, and
// marks platforms whose files are not in the newest release yet.
(function () {
  "use strict";

  const meta = document.querySelector('meta[name="repository"]');
  let repo = meta && /^[\w.-]+\/[\w.-]+$/.test(meta.content) ? meta.content : "";
  // On a github.io address the repository can be worked out from the URL.
  if (!repo && location.hostname.endsWith(".github.io")) {
    const owner = location.hostname.split(".")[0];
    const name = location.pathname.split("/").filter(Boolean)[0] || `${owner}.github.io`;
    repo = `${owner}/${name}`;
  }

  const platform = (() => {
    const ua = navigator.userAgent;
    const hint = navigator.userAgentData && navigator.userAgentData.platform;
    const p = (hint || navigator.platform || ua).toLowerCase();
    if (/android|iphone|ipad|ipod/i.test(ua)) return "";
    if (p.includes("win")) return "windows";
    if (p.includes("mac")) return "mac";
    if (p.includes("linux") || p.includes("x11")) return "linux";
    return "";
  })();
  const names = { windows: "Windows", mac: "macOS", linux: "Linux" };

  const releases = repo ? `https://github.com/${repo}/releases` : "";
  const latest = (file) => `${releases}/latest/download/${file}`;

  for (const a of document.querySelectorAll("[data-repo-link]")) {
    if (!repo) continue;
    a.href = `https://github.com/${repo}`;
    a.hidden = false;
  }
  for (const a of document.querySelectorAll("[data-releases-link]")) if (repo) a.href = releases;
  for (const a of document.querySelectorAll("[data-asset-link]")) if (repo) a.href = latest(a.dataset.assetLink);
  for (const a of document.querySelectorAll("[data-asset]")) {
    if (repo) a.href = latest(a.dataset.asset);
    a.setAttribute("download", "");
  }

  // The visitor's own system goes first and is marked.
  const primary = document.getElementById("primary-download");
  const primaryMeta = document.getElementById("primary-meta");
  const mine = platform && document.querySelector(`.platform[data-platform="${platform}"]`);
  if (mine) {
    mine.classList.add("mine");
    mine.querySelector(".here").hidden = false;
    mine.parentElement.prepend(mine);
    const first = mine.querySelector("[data-asset]");
    primary.textContent = `Download for ${names[platform]}`;
    if (repo) primary.href = first.href;
  }

  const size = (bytes) => {
    const mb = bytes / 1048576;
    return mb >= 1000 ? `${(mb / 1024).toFixed(1)} GB` : `${Math.round(mb)} MB`;
  };
  const day = (iso) =>
    new Date(iso).toLocaleDateString(undefined, { year: "numeric", month: "long", day: "numeric" });

  if (!repo) {
    primaryMeta.textContent = "";
    return;
  }

  fetch(`https://api.github.com/repos/${repo}/releases/latest`, { headers: { Accept: "application/vnd.github+json" } })
    .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
    .then((release) => {
      const assets = new Map((release.assets || []).map((a) => [a.name, a]));
      const version = release.tag_name || release.name || "";
      for (const a of document.querySelectorAll("[data-asset]")) {
        const found = assets.get(a.dataset.asset);
        const label = a.querySelector(".size");
        if (found) {
          label.textContent = size(found.size);
        } else {
          // Not in this release yet, for example while a platform is still being built.
          a.classList.add("soon");
          a.removeAttribute("href");
          a.setAttribute("aria-disabled", "true");
          label.textContent = "Coming soon";
        }
      }
      document.getElementById("release-line").textContent =
        `Version ${version.replace(/^v/, "")}, released ${day(release.published_at)}.`;
      if (mine) {
        const first = mine.querySelector("[data-asset]");
        if (first.classList.contains("soon")) {
          primary.textContent = "See all downloads";
          primary.href = "#download";
          primaryMeta.textContent = `${names[platform]} is coming soon. Version ${version.replace(/^v/, "")} is out for other systems.`;
        } else {
          primaryMeta.textContent = `Version ${version.replace(/^v/, "")} · ${first.querySelector(".size").textContent}`;
        }
      } else {
        primaryMeta.textContent = `Version ${version.replace(/^v/, "")}`;
      }
      if (release.body && release.body.trim()) {
        document.getElementById("notes-version").textContent = version;
        // Release notes are shown as plain text, never as HTML.
        document.getElementById("notes-body").textContent = release.body.trim();
        document.getElementById("notes").hidden = false;
      }
    })
    .catch(() => {
      // GitHub could not be reached or there is no release yet; the links still point at the newest release.
      primaryMeta.textContent = "";
    });
})();
