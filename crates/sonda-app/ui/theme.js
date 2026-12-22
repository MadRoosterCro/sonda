// Runs in the head, so the right theme is set before the first paint.
// The choice is "system", "light" or "dark"; anything else counts as "system".
(function () {
  const root = document.documentElement;
  const dark = window.matchMedia("(prefers-color-scheme: dark)");
  let choice = "system";
  try {
    const stored = JSON.parse(localStorage.getItem("sonda.settings") || "{}");
    if (stored && typeof stored.theme === "string") choice = stored.theme;
  } catch {
    choice = "system";
  }
  const resolved = () => {
    const fixed = choice === "light" || choice === "dark";
    return fixed ? choice : dark.matches ? "dark" : "light";
  };
  const apply = () => {
    root.dataset.theme = resolved();
  };
  // The design system's theme change: a circle opening from where the click was.
  // Without View Transitions, or with reduced motion, the theme changes at once.
  window.setTheme = (next, event) => {
    choice = next;
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const same = root.dataset.theme === resolved();
    if (!document.startViewTransition || reduce || same) return apply();
    const x = event && event.clientX ? event.clientX : window.innerWidth / 2;
    const y = event && event.clientY ? event.clientY : window.innerHeight / 2;
    const [width, height] = [window.innerWidth, window.innerHeight];
    const reach = Math.hypot(Math.max(x, width - x), Math.max(y, height - y));
    root.style.setProperty("--vt-x", `${x}px`);
    root.style.setProperty("--vt-y", `${y}px`);
    root.style.setProperty("--vt-r", `${reach}px`);
    document.startViewTransition(apply);
  };
  if (/Mac/.test(navigator.platform || "")) root.classList.add("is-mac");
  apply();
  dark.addEventListener("change", apply);
})();
