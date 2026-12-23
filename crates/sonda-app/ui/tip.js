"use strict";

// Tooltips: a short explanation beside an element, on hover and on keyboard focus.
// One bubble serves the whole window. The figures are the design system's
// (components/Tooltip): half a second of rest before it shows, at once when another
// was showing less than 300 ms ago, 8 px above the element.
const TIP_WAIT_MS = 500;
const TIP_GRACE_MS = 300;
const TIP_GAP_PX = 8;
// The bubble keeps this far from the window's edge, the same as its gap.
const TIP_EDGE_PX = TIP_GAP_PX;
const TIP_ID = "sd-tip";

// Gives `node` a tooltip, with the shortcut's keys when it has one. A button whose
// words say what it does has the keys alone. Neither text nor keys takes the
// tooltip away.
function setTip(node, text, keys) {
  node.removeAttribute("title");
  delete node.dataset.tip;
  delete node.dataset.tipKeys;
  if (!text && !keys) return node;
  node.dataset.tip = text || "";
  if (keys) node.dataset.tipKeys = keys;
  return node;
}

// A tooltip on something that is not a control: the keyboard can stop at it, so the
// tooltip is not for the mouse alone.
function tipped(node, tip) {
  if (tip) node.tabIndex = 0;
  return setTip(node, tip);
}

// A short form with its explanation the first time `key` comes up on a screen, and
// as plain words after that. `seen` holds the keys that have come up.
function abbrOnce(seen, key, text, tip) {
  if (seen.has(key)) return text;
  seen.add(key);
  return abbr(text, tip);
}

// A word or short form that explains itself on hover and on keyboard focus.
function abbr(text, tip) {
  return tip ? tipped(el("span", "sd-abbr", text), tip) : text;
}

// How long to wait before showing: not at all from the keyboard or just after
// another tooltip.
function tipWait(now, hiddenAt, byKeyboard) {
  if (byKeyboard || now - hiddenAt <= TIP_GRACE_MS) return 0;
  return TIP_WAIT_MS;
}

// Where the bubble goes: centred above the element, below when there is no room,
// and never outside the window. `arrow` is where its pointer sits, from its left edge.
function tipPlace(target, size, viewWidth) {
  const centre = target.left + target.width / 2;
  const most = Math.max(viewWidth - TIP_EDGE_PX - size.width, TIP_EDGE_PX);
  const left = Math.min(Math.max(centre - size.width / 2, TIP_EDGE_PX), most);
  const above = target.top - TIP_GAP_PX - size.height;
  const below = above < 0;
  const top = below ? target.bottom + TIP_GAP_PX : above;
  return { left, top, below, arrow: centre - left };
}

function tipBubble(node) {
  const bubble = el("span", "sd-tip", node.dataset.tip);
  bubble.id = TIP_ID;
  bubble.setAttribute("role", "tooltip");
  if (node.dataset.tipKeys) bubble.append(el("span", "sd-kbd", node.dataset.tipKeys));
  // a tooltip that only repeats the element's name is not read out twice, unless
  // it also names the keys
  const named = node.getAttribute("aria-label") === node.dataset.tip;
  const repeats = named && !node.dataset.tipKeys;
  if (repeats) bubble.setAttribute("aria-hidden", "true");
  else node.setAttribute("aria-describedby", TIP_ID);
  return bubble;
}

function placeBubble(bubble, node) {
  const place = tipPlace(node.getBoundingClientRect(), bubble.getBoundingClientRect(),
    document.documentElement.clientWidth);
  bubble.classList.toggle("sd-tip--below", place.below);
  bubble.style.left = `${place.left + window.scrollX}px`;
  bubble.style.top = `${place.top + window.scrollY}px`;
  bubble.style.setProperty("--tip-arrow", `${place.arrow}px`);
}

// The one tooltip of the window: the element it belongs to, its bubble once shown,
// and the element a click has just used, which stays quiet until the pointer leaves.
const TIP = {
  node: null, bubble: null, timer: 0, hiddenAt: -Infinity, byKeyboard: false, spent: null,
};

// The same element, or the one drawn anew in its place.
function sameTipOwner(a, b) {
  return Boolean(a && b) && (a === b || (a.id !== "" && a.id === b.id));
}

function hideTip() {
  clearTimeout(TIP.timer);
  if (TIP.bubble) {
    TIP.bubble.remove();
    TIP.node.removeAttribute("aria-describedby");
    TIP.hiddenAt = performance.now();
  }
  TIP.node = null;
  TIP.bubble = null;
}

function showTip(node) {
  // drawn anew or left without words while it waited: there is nothing to say
  if (!node.isConnected || node.dataset.tip === undefined) return;
  TIP.bubble = tipBubble(node);
  document.body.append(TIP.bubble);
  placeBubble(TIP.bubble, node);
}

function pointTip(node, byKeyboard) {
  if (!sameTipOwner(node, TIP.spent)) TIP.spent = null;
  if (node === TIP.node) return;
  hideTip();
  if (!node || TIP.spent) return;
  TIP.node = node;
  TIP.byKeyboard = byKeyboard;
  const wait = tipWait(performance.now(), TIP.hiddenAt, byKeyboard);
  TIP.timer = setTimeout(() => showTip(node), wait);
}

// A click uses the tooltip up; a scroll moves the one the keyboard asked for, since
// focus itself scrolls its element into view, and closes the one under the mouse.
function tipEnds() {
  document.addEventListener("mousedown", () => {
    TIP.spent = TIP.node;
    hideTip();
  }, true);
  document.addEventListener("scroll", () => {
    if (TIP.bubble && TIP.byKeyboard) placeBubble(TIP.bubble, TIP.node);
    else hideTip();
  }, true);
  document.addEventListener("focusout", hideTip, true);
  document.addEventListener("mouseleave", hideTip);
  // a redraw that takes the element away takes its tooltip too
  const orphaned = () => {
    if (TIP.node && !TIP.node.isConnected) hideTip();
  };
  new MutationObserver(orphaned).observe(document.body, { childList: true, subtree: true });
  document.addEventListener("keydown", (event) => {
    if (event.key !== "Escape" || !TIP.bubble) return;
    // from the keyboard this Escape closes the tooltip and nothing else; under the
    // mouse the key still does what the tooltip may itself name
    if (TIP.byKeyboard) {
      event.stopPropagation();
      event.preventDefault();
    }
    hideTip();
  }, true);
}

function startTips() {
  const owner = (event) => (event.target.closest ? event.target.closest("[data-tip]") : null);
  // a finger has no hover: the element's own name says what it does
  const hovers = window.matchMedia("(hover: hover)");
  document.addEventListener("mouseover", (event) => {
    if (hovers.matches) pointTip(owner(event), false);
  });
  document.addEventListener("focusin", (event) => {
    const node = owner(event);
    pointTip(node && node.matches(":focus-visible") ? node : null, true);
  });
  tipEnds();
}
