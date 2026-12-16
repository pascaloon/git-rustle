const root = document.documentElement;
const themeButton = document.querySelector("#theme");
const views = document.querySelectorAll("[data-view]");
const preview = document.querySelector("#preview");
const screenshot = preview.querySelector("img");
const caption = document.querySelector("figcaption");
const dialog = document.querySelector("dialog");
const selectedView = () => document.querySelector('[data-view][aria-pressed="true"]');

function showView(view) {
  for (const button of views) {
    button.setAttribute("aria-pressed", String(button === view));
  }
  const name = view.textContent.trim();
  const src = "assets/" + view.dataset.view + "-" + root.dataset.theme + ".webp";
  preview.href = src;
  preview.setAttribute("aria-label", "Enlarge " + name + " screenshot");
  screenshot.src = src;
  screenshot.alt = "Git Rustle showing " + name + " in the " + root.dataset.theme + " theme.";
  caption.textContent = view.dataset.description;
}

function setTheme(theme) {
  root.dataset.theme = theme;
  const dark = theme === "dark";
  themeButton.querySelector("use").setAttribute("href", dark ? "#sun" : "#moon");
  themeButton.title = dark ? "Switch to light theme" : "Switch to dark theme";
  themeButton.setAttribute("aria-label", themeButton.title);
  document.querySelector('meta[name="theme-color"]').content =
    getComputedStyle(root).getPropertyValue("--bg").trim();
  showView(selectedView());
}

let initialTheme = "dark";
try {
  if (localStorage.getItem("git-rustle:theme") === "light") initialTheme = "light";
} catch { /* Storage is optional. */ }
setTheme(initialTheme);
themeButton.hidden = false;
root.classList.add("js");
themeButton.addEventListener("click", () => {
  setTheme(root.dataset.theme === "dark" ? "light" : "dark");
  try {
    localStorage.setItem("git-rustle:theme", root.dataset.theme);
  } catch { /* Keep the selection for this page. */ }
});

for (const view of views) {
  view.addEventListener("click", () => showView(view));
}

preview.addEventListener("click", (event) => {
  if (!dialog.showModal || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
  event.preventDefault();
  const enlarged = dialog.querySelector("img");
  enlarged.src = screenshot.src;
  enlarged.alt = screenshot.alt;
  dialog.showModal();
  // On phones, start at the relevant pane of the full-width screenshot.
  const viewport = dialog.querySelector("div");
  const offset = (viewport.scrollWidth - viewport.clientWidth) * Number(selectedView().dataset.focus);
  viewport.scrollTo(offset, 0);
});
dialog.addEventListener("click", (event) => {
  if (event.target === dialog) dialog.close();
});

// The download and release links work even if the API is unavailable.
async function loadVersion() {
  const key = "git-rustle:latest";
  let tag;
  try {
    tag = JSON.parse(sessionStorage.getItem(key))?.tag;
  } catch { /* Ignore inaccessible or invalid cache entries. */ }
  if (!tag) {
    const response = await fetch("https://api.github.com/repos/pascaloon/git-rustle/releases/latest");
    if (!response.ok) return;
    tag = (await response.json()).tag_name;
  }
  if (!/^v?\d+\.\d+\.\d+$/.test(tag)) return;
  for (const version of document.querySelectorAll("[data-version]")) version.textContent = tag;
  try {
    sessionStorage.setItem(key, JSON.stringify({ tag }));
  } catch { /* Caching is optional. */ }
}
loadVersion().catch(() => {});
