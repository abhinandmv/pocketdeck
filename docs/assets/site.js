// Shared by both pages: the computer picker, copy buttons and the download links.
const REPO = "abhinandmv/pocketdeck";
const RAW = `https://raw.githubusercontent.com/${REPO}/main`;
export const INSTALL = {
  mac: `curl -fsSL ${RAW}/install.sh | bash`,
  win: `irm ${RAW}/install.ps1 | iex`,
};

export function detectOs() {
  const p = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
  return /win/i.test(p) ? "win" : "mac";
}

/** Copies the text of `button.dataset.copy` (or of the element it names) and says so on the button. */
export function wireCopy(root = document) {
  root.querySelectorAll("[data-copy-from]").forEach((button) => {
    button.addEventListener("click", async () => {
      const text = document.getElementById(button.dataset.copyFrom).textContent;
      try {
        await navigator.clipboard.writeText(text);
        button.textContent = "Copied";
      } catch {
        button.textContent = "Select it and copy";
      }
      setTimeout(() => (button.textContent = "Copy"), 2000);
    });
  });
}

/** A segmented control: buttons with data-value inside `el`; calls onPick(value). */
export function segmented(el, value, onPick, attr = "aria-selected") {
  const buttons = [...el.querySelectorAll("button[data-value]")];
  const show = (v) => buttons.forEach((b) => b.setAttribute(attr, String(b.dataset.value === v)));
  buttons.forEach((b) => b.addEventListener("click", () => { show(b.dataset.value); onPick(b.dataset.value); }));
  show(value);
}

/**
 * Points [data-asset] links at the latest release's files. Their names carry the version, so they're
 * looked up; if GitHub can't be reached, the links stay on the Releases page.
 */
export async function wireDownloads() {
  const links = document.querySelectorAll("a[data-asset]");
  if (!links.length) return;
  try {
    const res = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`);
    if (!res.ok) return;
    const { assets } = await res.json();
    links.forEach((a) => {
      const re = new RegExp(a.dataset.asset);
      const asset = assets.find((x) => re.test(x.name));
      if (asset) a.href = asset.browser_download_url;
    });
  } catch {
    // offline or rate-limited: the Releases page still works
  }
}
