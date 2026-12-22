// Runs in the head, so the right theme is set before the first paint.
// The choice is "system", "light" or "dark"; anything else counts as "system".
(function () {
  const dark = window.matchMedia("(prefers-color-scheme: dark)");
  let choice = "system";
  try {
    const stored = JSON.parse(localStorage.getItem("sonda.settings") || "{}");
    if (stored && typeof stored.theme === "string") choice = stored.theme;
  } catch {
    choice = "system";
  }
  const apply = () => {
    const fixed = choice === "light" || choice === "dark";
    document.documentElement.dataset.theme = fixed ? choice : dark.matches ? "dark" : "light";
  };
  window.setTheme = (next) => {
    choice = next;
    apply();
  };
  apply();
  dark.addEventListener("change", apply);
})();
