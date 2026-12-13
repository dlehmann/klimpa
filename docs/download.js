// Direct downloads of the latest release. The file names contain the version, so GitHub is asked
// for them, but only on a click: the privacy notice promises no requests to other servers before.
// Without JavaScript, or if the request fails, the links lead to the release page.
"use strict";

const LATEST = "https://api.github.com/repos/dlehmann/klimpa/releases/latest";

async function assetUrl(ending) {
  const response = await fetch(LATEST, { signal: AbortSignal.timeout(5000) });
  if (!response.ok) throw new Error(`GitHub answered ${response.status}`);
  const { assets } = await response.json();
  return assets.find((asset) => asset.name.endsWith(ending)).browser_download_url;
}

for (const link of document.querySelectorAll("a[data-asset]")) {
  link.addEventListener("click", async (event) => {
    // Opening in a new tab or window keeps leading to the release page.
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    location.href = await assetUrl(link.dataset.asset).catch(() => link.href);
  });
}

if (navigator.userAgent.includes("Windows")) document.querySelector('[name="system"][value="windows"]').checked = true;
