// Fills in the newest release's version, file sizes and notes from GitHub.
// The download links work without this script: /releases/latest/download/<file> always
// redirects to the newest release. The API call only adds the version, sizes and notes, and
// marks files that are not in the newest release yet. All three platforms are shown equally.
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
  if (!repo) return;

  // Links written as https://github.com/__REPOSITORY__/... when the page was not processed.
  for (const a of document.querySelectorAll('a[href*="__REPOSITORY__"]')) {
    a.href = a.getAttribute("href").replace("__REPOSITORY__", repo);
  }

  const size = (bytes) => {
    const mb = bytes / 1048576;
    return mb >= 1000 ? `${(mb / 1024).toFixed(1)} GB` : `${Math.round(mb)} MB`;
  };
  const day = (iso) =>
    new Date(iso).toLocaleDateString(undefined, { year: "numeric", month: "long", day: "numeric" });

  fetch(`https://api.github.com/repos/${repo}/releases/latest`, { headers: { Accept: "application/vnd.github+json" } })
    .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
    .then((release) => {
      const assets = new Map((release.assets || []).map((a) => [a.name, a]));
      const version = (release.tag_name || release.name || "").replace(/^v/, "");
      for (const a of document.querySelectorAll("[data-asset]")) {
        const found = assets.get(a.dataset.asset);
        const label = a.querySelector(".size");
        if (found) {
          if (label) label.textContent = size(found.size);
          a.setAttribute("download", "");
        } else {
          // Not in this release yet, for example while a platform is still being built.
          a.classList.add("soon");
          a.removeAttribute("href");
          a.setAttribute("aria-disabled", "true");
          if (label) label.textContent = "coming soon";
          else a.title = "Coming soon";
        }
      }
      const line = document.querySelector("[data-release-line]");
      if (line && version) line.textContent = `Version ${version}, released ${day(release.published_at)} · same features on all three · no telemetry`;
      if (release.body && release.body.trim()) {
        document.getElementById("notes-version").textContent = version;
        // Release notes are shown as plain text, never as HTML.
        document.getElementById("notes-body").textContent = release.body.trim();
        document.getElementById("notes").hidden = false;
      }
    })
    .catch(() => {
      // No release yet, or GitHub could not be reached: the links still point at the newest release.
    });
})();
