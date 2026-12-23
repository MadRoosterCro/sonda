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

// Gives `node` a tooltip, with the shortcut's keys when it has one. No text takes
// the tooltip away.
function setTip(node, text, keys) {
  node.removeAttribute("title");
  delete node.dataset.tip;
  delete node.dataset.tipKeys;
  if (!text) return node;
  node.dataset.tip = text;
  if (keys) node.dataset.tipKeys = keys;
  return node;
}

// A tooltip on something that is not a control: the keyboard can stop at it, so the
// tooltip is not for the mouse alone.
function tipped(node, tip) {
  if (tip) node.tabIndex = 0;
  return setTip(node, tip);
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

function startTips() {
  const shown = { node: null, bubble: null, timer: 0, hiddenAt: -Infinity };
  const hide = () => {
    clearTimeout(shown.timer);
    if (shown.bubble) {
      shown.bubble.remove();
      shown.node.removeAttribute("aria-describedby");
      shown.hiddenAt = performance.now();
    }
    shown.node = null;
    shown.bubble = null;
  };
  const show = (node) => {
    // drawn anew while it waited: there is nothing to point at
    if (!node.isConnected) return;
    shown.bubble = tipBubble(node);
    document.body.append(shown.bubble);
    placeBubble(shown.bubble, node);
  };
  const point = (node, byKeyboard) => {
    if (node === shown.node) return;
    hide();
    if (!node) return;
    shown.node = node;
    const wait = tipWait(performance.now(), shown.hiddenAt, byKeyboard);
    shown.timer = setTimeout(() => show(node), wait);
  };
  const owner = (event) => (event.target.closest ? event.target.closest("[data-tip]") : null);
  // a finger has no hover: the element's own name says what it does
  const hovers = window.matchMedia("(hover: hover)");
  document.addEventListener("mouseover", (event) => {
    if (hovers.matches) point(owner(event), false);
  });
  document.addEventListener("focusin", (event) => {
    const node = owner(event);
    point(node && node.matches(":focus-visible") ? node : null, true);
  });
  for (const gone of ["focusout", "mousedown", "scroll"]) {
    document.addEventListener(gone, hide, true);
  }
  document.addEventListener("mouseleave", hide);
  // a redraw that takes the element away takes its tooltip too
  const orphaned = () => {
    if (shown.node && !shown.node.isConnected) hide();
  };
  new MutationObserver(orphaned).observe(document.body, { childList: true, subtree: true });
  document.addEventListener("keydown", (event) => {
    if (event.key !== "Escape" || !shown.bubble) return;
    // this Escape closes the tooltip and nothing else
    event.stopPropagation();
    event.preventDefault();
    hide();
  }, true);
}
