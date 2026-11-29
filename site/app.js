/* =========================================================
   Spotbeam — interactive demo
   ========================================================= */
(() => {
  "use strict";

  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));
  const reduceMotion = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const wait = (ms) => new Promise((r) => setTimeout(r, reduceMotion ? 0 : ms));
  const clamp = (v, a, b) => Math.max(a, Math.min(b, v));

  /* ---------- Page chrome: nav border, reveal, copy ---------- */
  const nav = $("#nav");
  const onScroll = () => nav.classList.toggle("scrolled", scrollY > 8);
  addEventListener("scroll", onScroll, { passive: true });
  onScroll();

  const io = new IntersectionObserver(
    (entries) => entries.forEach((e) => {
      if (e.isIntersecting) { e.target.classList.add("in"); io.unobserve(e.target); }
    }),
    { threshold: 0.15, rootMargin: "0px 0px -40px 0px" }
  );
  $$(".reveal").forEach((el) => io.observe(el));

  const copyBtn = $("#copyBtn");
  copyBtn.addEventListener("click", async () => {
    try { await navigator.clipboard.writeText($("#cmd").textContent.trim()); } catch (_) { /* ignore */ }
    copyBtn.classList.add("ok");
    copyBtn.innerHTML = '<svg class="ico"><use href="#i-check"/></svg>';
    setTimeout(() => {
      copyBtn.classList.remove("ok");
      copyBtn.innerHTML = '<svg class="ico"><use href="#i-copy"/></svg>';
    }, 1600);
  });

  /* ---------- Demo content ---------- */
  const SCENES = {
    checkout: {
      ask: "Something's off here. What's wrong?",
      notePh: "e.g. this looks broken",
      spots: {
        pay: `<p>The <strong>Place order</strong> button is cutting off its own label. It has a fixed <code>width: 132px</code> with <code>overflow: hidden</code>, so "Place order · $84.00" gets clipped to "Place order · $8".</p>
<pre><code>.pay-btn {
  width: auto;
  min-width: 132px;
  padding-inline: 20px;
}</code></pre>
<p>Also, the $84.00 itself looks wrong. The promo isn't being subtracted.</p>`,
        total: `<p>The total doesn't include the promo code. <code>$78 + $6 − $10</code> = <strong>$74.00</strong>, but it shows $84.00.</p>
<p>It looks like the discount gets calculated but is never subtracted:</p>
<pre><code>total = subtotal + shipping - discount;</code></pre>`,
        image: `<p>That product image <strong>failed to load</strong>. The browser is showing the placeholder for <code>img_ceramic_mug.jpg</code>.</p>
<p>The path probably has a typo, or the file wasn't deployed. Check the Network tab for a 404, and add a fallback image so the row doesn't look broken.</p>`,
        promo: `<p>The promo field itself is fine. <code>WELCOME10</code> applied and shows <strong>−$10.00</strong> in the summary.</p>
<p>The problem is further down: the total ignores the discount. Try pointing at the total. 👀</p>`,
        items: `<p>That's the cart: three items adding up to a <strong>$78.00</strong> subtotal, and the math checks out.</p>
<p>One thing does stand out: the mug's thumbnail isn't loading. And something in the order summary on the right doesn't add up.</p>`,
      },
      full: `<p>I can see a few problems on this checkout page:</p>
<p>1. <strong>The total is wrong.</strong> It should be $74.00 because the $10 promo isn't subtracted.<br>2. <strong>The Place order button is cut off</strong> because of a fixed width.<br>3. <strong>The mug image is broken.</strong> <code>img_ceramic_mug.jpg</code> didn't load.</p>
<p>Want me to start with the total? That one costs real money.</p>`,
      miss: `<p>Nothing looks broken in that spot. It's just the page layout.</p>
<p>Hint: check the order summary on the right. Something there doesn't add up.</p>`,
    },
    dashboard: {
      ask: "Can you explain this?",
      notePh: "e.g. is this right?",
      spots: {
        nan: `<p>The conversion card shows <strong>NaN%</strong> because it's dividing by something that isn't a number yet. Most likely <code>sessions</code> is still <code>undefined</code> on the first render.</p>
<pre><code>const rate = sessions
  ? (orders / sessions) * 100
  : 0;</code></pre>
<p>Better yet, show a loading state until the data is ready.</p>`,
        dip: `<p>Thursday drops to <strong>$0</strong>, while every other day is between $6k and $9k.</p>
<p>A drop all the way to zero usually means <strong>missing data</strong>, not a real sales crash. Before anyone panics, check whether Thursday's data import ran. A timezone boundary is a common cause.</p>`,
        legend: `<p>The legend colors are <strong>swapped</strong>. "This week" shows the grey dashed line, but this week's data is the solid blue line.</p>
<p>Swap the colors in the legend config so it matches the chart.</p>`,
        kpi: `<p>Revenue, orders, and average order all agree: <code>$48.2k ÷ 1,284</code> ≈ <strong>$37.54</strong>. 👍</p>
<p>The <strong>Conversion</strong> card next to them is the odd one out.</p>`,
        chart: `<p>That's the weekly revenue chart. Most of the week is trending up compared with last week.</p>
<p>Look more closely at <strong>Thursday</strong>, though, and at the legend colors.</p>`,
      },
      full: `<p>Here's what I see on this dashboard:</p>
<p>1. <strong>Conversion shows NaN%.</strong> It's dividing by an undefined value.<br>2. <strong>Thursday's revenue is $0.</strong> That's almost certainly missing data.<br>3. <strong>The legend colors are swapped.</strong></p>
<p>The rest of the numbers (revenue, orders, average order) are consistent.</p>`,
      miss: `<p>That part of the dashboard looks normal.</p>
<p>Hint: one of the stat cards and one of the days on the chart look suspicious.</p>`,
    },
    editor: {
      ask: "Why is this failing?",
      notePh: "e.g. why the red squiggle?",
      spots: {
        squiggle: `<p><code>cart.items</code> is <strong>undefined</strong> at this point. <code>fetchCart</code> most likely returns a wrapped response like <code>{ data: { items } }</code>, not <code>{ items }</code>.</p>
<pre><code>const { items = [] } =
  (await fetchCart(userId)).data ?? {};
const rows = items.map(/* … */);</code></pre>
<p>That's also what's crashing the dev server below.</p>`,
        terminal: `<p>The crash happens on <strong>line 5 of <code>cart.ts</code></strong>. <code>cart.items</code> is undefined, so calling <code>.map</code> on it throws an error.</p>
<p>The API probably wraps the result. Log <code>cart</code> once to confirm, then read <code>cart.data.items</code>, or fall back to <code>[]</code>.</p>`,
        import: `<p>The import is fine. <code>fetchCart</code> is found in <code>./api</code>.</p>
<p>The bug is in how its result is used on <strong>line 5</strong>.</p>`,
        tree: `<p>That's the project file list. <code>cart.ts</code> is open, and the dot means it has unsaved changes.</p>
<p>Nothing's wrong there. The red squiggle on line 5 is the thing to look at.</p>`,
      },
      full: `<p>The dev server is crashing with <code>TypeError: Cannot read properties of undefined (reading 'map')</code>.</p>
<p>The error points at <strong>line 5</strong>: <code>cart.items</code> is undefined because <code>fetchCart</code> probably returns <code>{ data: { items } }</code>. Read <code>cart.data.items</code> instead, or fall back to an empty list.</p>`,
      miss: `<p>That bit of code looks fine on its own.</p>
<p>Hint: look for the red squiggle, or the error in the terminal.</p>`,
    },
  };

  const WELCOME = `<p>Hi! I can see whatever you <strong>beam</strong> me.</p>
<p>Press <strong>Start pointing</strong> (or <code>Ctrl</code> <code>Alt</code> <code>A</code>), then click or drag over anything on the screen that looks off.</p>`;

  /* ---------- Demo elements & state ---------- */
  const screen = $("#screen");
  const overlay = $("#overlay");
  const selEl = $("#sel");
  const dimsEl = $("#dims");
  const reticle = $("#reticle");
  const banner = $("#banner");
  const note = $("#note");
  const noteInput = $("#noteInput");
  const flash = $("#flash");
  const startBtn = $("#startBtn");
  const startLabel = $("#startLabel");
  const startKeys = $("#startKeys");
  const log = $("#log");
  const tray = $("#tray");
  const compose = $("#compose");
  const prompt = $("#prompt");
  const sendBtn = $("#sendBtn");
  const stepper = $("#stepper");
  const winTitle = $("#winTitle");
  const demo = $("#demo");

  const state = {
    mode: "point",     // point | capture
    scene: "checkout",
    phase: "idle",     // idle | armed | noting | beaming | ready | answering
    drag: null,
    sel: null,
    pending: null,
    typeToken: 0,
  };

  const activeScene = () => $(`.scene[data-scene="${state.scene}"]`, screen);
  const busy = () => state.phase === "beaming" || state.phase === "answering";

  function setStep(n) {
    $$("li", stepper).forEach((li, i) => {
      li.classList.toggle("is-active", i + 1 === n);
      li.classList.toggle("is-done", i + 1 < n);
    });
  }

  /* ---------- Mode & scene ---------- */
  function setMode(mode) {
    state.mode = mode;
    $$(".seg-btn").forEach((b) => {
      const on = b.dataset.mode === mode;
      b.classList.toggle("is-active", on);
      b.setAttribute("aria-selected", on);
    });
    startLabel.textContent = mode === "point" ? "Start pointing" : "Quick capture";
    startKeys.lastElementChild.textContent = mode === "point" ? "A" : "S";
    $(".start-ico use", startBtn).setAttribute("href", mode === "point" ? "#i-reticle" : "#i-capture");
    if (state.phase === "armed" || state.phase === "noting") { cancel(); arm(); }
  }

  function setScene(name) {
    if (name === state.scene || busy()) return;
    if (state.phase === "armed" || state.phase === "noting") cancel();
    state.scene = name;
    $$(".pill").forEach((p) => p.classList.toggle("is-active", p.dataset.scene === name));
    $$(".scene", screen).forEach((s) => s.classList.toggle("is-active", s.dataset.scene === name));
    winTitle.style.opacity = 0;
    setTimeout(() => { winTitle.textContent = activeScene().dataset.title; winTitle.style.opacity = 1; }, 150);
  }

  $$(".seg-btn").forEach((b) => b.addEventListener("click", () => setMode(b.dataset.mode)));
  $$(".pill").forEach((p) => p.addEventListener("click", () => setScene(p.dataset.scene)));

  /* ---------- Arm / cancel ---------- */
  function resetOverlay() {
    overlay.className = "overlay";
    state.drag = null;
    state.sel = null;
  }

  function arm() {
    if (busy()) return;
    resetOverlay();
    state.phase = "armed";
    screen.classList.add("armed");
    banner.innerHTML = state.mode === "point"
      ? "Click a spot or drag a box · <kbd>Esc</kbd> to cancel"
      : "Drag a region · click to grab the whole window · <kbd>Esc</kbd>";
    // Restart banner animation
    banner.style.animation = "none"; void banner.offsetWidth; banner.style.animation = "";
    setStep(2);
  }

  function cancel() {
    resetOverlay();
    screen.classList.remove("armed");
    state.phase = state.pending ? "ready" : "idle";
    setStep(state.pending ? 3 : 1);
  }

  startBtn.addEventListener("click", arm);

  /* ---------- Pointer interaction ---------- */
  const rel = (e) => {
    const r = screen.getBoundingClientRect();
    return { x: clamp(e.clientX - r.left, 0, r.width), y: clamp(e.clientY - r.top, 0, r.height) };
  };

  overlay.addEventListener("pointermove", (e) => {
    const p = rel(e);
    overlay.style.setProperty("--mx", p.x + "px");
    overlay.style.setProperty("--my", p.y + "px");
    const d = state.drag;
    if (!d) return;
    if (!d.moved && Math.hypot(p.x - d.x, p.y - d.y) > 6) {
      d.moved = true;
      overlay.classList.add("box", "has-sel");
    }
    if (d.moved) {
      const x = Math.min(d.x, p.x), y = Math.min(d.y, p.y);
      const w = Math.abs(p.x - d.x), h = Math.abs(p.y - d.y);
      Object.assign(selEl.style, { left: x + "px", top: y + "px", width: w + "px", height: h + "px" });
      dimsEl.textContent = `${Math.round(w)} × ${Math.round(h)}`;
      dimsEl.style.top = y < 34 ? "calc(100% + 6px)" : "-30px";
      d.box = { x, y, w, h };
    }
  });

  overlay.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || note.contains(e.target)) return;
    if (state.phase === "noting") { arm(); }
    if (state.phase !== "armed") return;
    const p = rel(e);
    overlay.style.setProperty("--mx", p.x + "px");
    overlay.style.setProperty("--my", p.y + "px");
    state.drag = { x: p.x, y: p.y, moved: false };
    overlay.setPointerCapture(e.pointerId);
    e.preventDefault();
  });

  overlay.addEventListener("pointerup", (e) => {
    const d = state.drag;
    if (!d || state.phase !== "armed") return;
    state.drag = null;
    const p = rel(e);
    if (d.moved && d.box && d.box.w >= 14 && d.box.h >= 14) {
      state.sel = { type: "box", ...d.box };
    } else if (state.mode === "capture") {
      state.sel = { type: "full", x: 0, y: 0, w: screen.clientWidth, h: screen.clientHeight };
    } else {
      state.sel = { type: "point", x: p.x, y: p.y };
      overlay.classList.remove("box");
      overlay.classList.add("point", "has-sel");
      overlay.style.setProperty("--px", p.x + "px");
      overlay.style.setProperty("--py", p.y + "px");
      reticle.style.left = p.x + "px";
      reticle.style.top = p.y + "px";
    }
    if (state.mode === "point") showNote();
    else beam();
  });

  overlay.addEventListener("pointercancel", () => { if (state.phase === "armed") arm(); });
  note.addEventListener("pointerdown", (e) => e.stopPropagation());

  function showNote() {
    state.phase = "noting";
    overlay.classList.add("noting");
    noteInput.value = "";
    noteInput.placeholder = `Add a note (${SCENES[state.scene].notePh})`;
    const W = screen.clientWidth, H = screen.clientHeight;
    const s = state.sel;
    const box = s.type === "point" ? { x: s.x - 32, y: s.y - 32, w: 64, h: 64 } : s;
    const nw = note.offsetWidth, nh = note.offsetHeight;
    let top = box.y + box.h + 12;
    if (top + nh > H - 8) top = box.y - nh - 12;
    if (top < 8) top = clamp(box.y + box.h / 2 - nh / 2, 8, H - nh - 8);
    const left = clamp(box.x + box.w / 2 - nw / 2, 8, W - nw - 8);
    note.style.left = left + "px";
    note.style.top = top + "px";
    noteInput.focus({ preventScroll: true });
    setStep(2);
  }

  note.addEventListener("submit", (e) => { e.preventDefault(); if (state.phase === "noting") beam(); });

  /* ---------- Regions & clone views ---------- */
  const ASPECT = 1.5;

  function fitRegion(r, aspect, pad) {
    const W = screen.clientWidth, H = screen.clientHeight;
    let { x, y, w, h } = r;
    x -= pad; y -= pad; w += pad * 2; h += pad * 2;
    const cx = x + w / 2, cy = y + h / 2;
    if (w / h < aspect) w = h * aspect; else h = w / aspect;
    if (w > W) { w = W; h = Math.min(H, w / aspect); }
    if (h > H) { h = H; w = Math.min(W, h * aspect); }
    x = clamp(cx - w / 2, 0, W - w);
    y = clamp(cy - h / 2, 0, H - h);
    return { x, y, w, h };
  }

  function makeView(region, outW, outH, marks = []) {
    const W = screen.clientWidth, H = screen.clientHeight;
    const v = document.createElement("div");
    v.className = "view";
    v.style.width = outW + "px";
    v.style.height = outH + "px";
    const s = Math.min(outW / region.w, outH / region.h);
    const ox = (outW - region.w * s) / 2 - region.x * s;
    const oy = (outH - region.h * s) / 2 - region.y * s;
    const c = activeScene().cloneNode(true);
    c.classList.add("clone");
    c.setAttribute("aria-hidden", "true");
    c.style.width = W + "px";
    c.style.height = H + "px";
    c.style.transform = `translate(${ox}px, ${oy}px) scale(${s})`;
    v.appendChild(c);
    const bg = getComputedStyle(activeScene()).backgroundColor;
    v.style.background = bg;
    for (const m of marks) {
      const el = document.createElement("span");
      if (m.type === "box") {
        el.className = "mark-box";
        Object.assign(el.style, {
          left: m.x * s + ox + "px", top: m.y * s + oy + "px",
          width: m.w * s + "px", height: m.h * s + "px",
        });
      } else {
        const d = Math.max(10, 34 * s);
        el.className = "mark-ret";
        Object.assign(el.style, {
          left: m.x * s + ox - d / 2 + "px", top: m.y * s + oy - d / 2 + "px",
          width: d + "px", height: d + "px",
        });
      }
      v.appendChild(el);
    }
    return v;
  }

  function capture() {
    const s = state.sel;
    const W = screen.clientWidth, H = screen.clientHeight;
    const full = { x: 0, y: 0, w: W, h: H };
    if (state.mode === "capture") {
      const region = s.type === "full" ? full : fitRegion(s, s.w / s.h, 0);
      return { kind: "capture", sel: s, region, views: [{ region, marks: [], tag: s.type === "full" ? "Window" : "Region" }] };
    }
    const crop = s.type === "point"
      ? fitRegion({ x: s.x - 60, y: s.y - 40, w: 120, h: 80 }, ASPECT, 0)
      : fitRegion(s, ASPECT, 10);
    const mark = s.type === "point" ? { type: "point", x: s.x, y: s.y } : { type: "box", ...s };
    return {
      kind: "point", sel: s, region: crop,
      views: [
        { region: crop, marks: s.type === "point" ? [mark] : [], tag: "Close-up" },
        { region: full, marks: [mark], tag: "Context" },
      ],
    };
  }

  /* ---------- Hotspot matching ---------- */
  function matchSpot(s) {
    if (s.type === "full") return "full";
    const sr = screen.getBoundingClientRect();
    const spots = $$("[data-spot]", activeScene()).map((el) => {
      const r = el.getBoundingClientRect();
      return { id: el.dataset.spot, x: r.left - sr.left, y: r.top - sr.top, w: r.width, h: r.height };
    }).filter((r) => r.w > 0 && r.h > 0);

    if (s.type === "point") {
      const hits = spots.filter((r) =>
        s.x >= r.x - 6 && s.x <= r.x + r.w + 6 && s.y >= r.y - 6 && s.y <= r.y + r.h + 6);
      hits.sort((a, b) => a.w * a.h - b.w * b.h);
      return hits[0] ? hits[0].id : "miss";
    }
    let best = null, bestScore = 0;
    for (const r of spots) {
      const ix = Math.max(0, Math.min(s.x + s.w, r.x + r.w) - Math.max(s.x, r.x));
      const iy = Math.max(0, Math.min(s.y + s.h, r.y + r.h) - Math.max(s.y, r.y));
      const inter = ix * iy;
      if (!inter) continue;
      const score = 0.65 * (inter / (r.w * r.h)) + 0.35 * (inter / (s.w * s.h));
      if (score > bestScore) { bestScore = score; best = r.id; }
    }
    // Big boxes that cover most of the window behave like a full capture.
    if (s.w * s.h > 0.6 * screen.clientWidth * screen.clientHeight) return "full";
    return bestScore > 0.12 ? best : "miss";
  }

  /* ---------- Beam! ---------- */
  async function beam() {
    state.phase = "beaming";
    screen.classList.add("busy");
    const noteText = noteInput.value.trim();
    noteInput.blur();
    const cap = capture();
    cap.spot = matchSpot(cap.sel);
    cap.note = noteText;
    cap.scene = state.scene;

    // Camera flash
    flash.classList.remove("go"); void flash.offsetWidth; flash.classList.add("go");
    await wait(140);

    // Build the chip (hidden) so we know where to fly to.
    tray.innerHTML = "";
    const chip = document.createElement("div");
    chip.className = "chip";
    chip.style.visibility = "hidden";
    const thumbs = document.createElement("span");
    thumbs.className = "thumbs";
    cap.views.forEach((v) => thumbs.appendChild(makeView(v.region, 42, 28, v.marks)));
    chip.innerHTML = `<span class="lbl"><svg><use href="#i-reticle"/></svg>spotbeam${cap.views.length > 1 ? " (2)" : ""}</span>`;
    chip.prepend(thumbs);
    const x = document.createElement("button");
    x.className = "x"; x.type = "button"; x.setAttribute("aria-label", "Remove capture"); x.textContent = "×";
    x.addEventListener("click", dropPending);
    chip.appendChild(x);
    tray.appendChild(chip);

    // Fly
    const sr = screen.getBoundingClientRect();
    const r = cap.region;
    const start = { x: sr.left + r.x, y: sr.top + r.y, w: r.w, h: r.h };
    const tgt = thumbs.firstElementChild.getBoundingClientRect();
    screen.classList.remove("armed");
    resetOverlay();

    if (!reduceMotion) {
      const scale = tgt.width / start.w;
      const midX = (start.x + tgt.left) / 2;
      const midY = Math.min(start.y, tgt.top) - 80;
      const frames = [
        { transform: `translate(${start.x}px, ${start.y}px) scale(1)`, opacity: 1 },
        { transform: `translate(${midX}px, ${midY}px) scale(${Math.max(scale, 0.45)})`, opacity: 1, offset: 0.5 },
        { transform: `translate(${tgt.left}px, ${tgt.top}px) scale(${scale})`, opacity: 0.9 },
      ];
      const flyers = [0, 1, 2].map((i) => {
        const f = makeView(r, r.w, r.h);
        f.classList.add("flyer");
        if (i) f.classList.add("ghost");
        f.style.width = r.w + "px";
        f.style.height = r.h + "px";
        f.style.left = "0"; f.style.top = "0";
        f.style.opacity = i ? String(0.35 - i * 0.12) : "1";
        f.style.zIndex = String(100 - i);
        f.style.transform = frames[0].transform;
        document.body.appendChild(f);
        return f.animate(frames, {
          duration: 820, delay: i * 55,
          easing: "cubic-bezier(.55,0,.2,1)", fill: "forwards",
        }).finished.then(() => f.remove());
      });
      await Promise.all(flyers);
    }

    chip.style.visibility = "";
    chip.style.animation = "none"; void chip.offsetWidth; chip.style.animation = "";
    state.pending = cap;
    state.phase = "ready";
    screen.classList.remove("busy");
    setStep(3);

    const text = cap.note || (cap.kind === "capture" ? "What's wrong in this screenshot?" : SCENES[cap.scene].ask);
    typeInto(prompt, text);
  }

  function dropPending() {
    state.pending = null;
    state.typeToken++;
    tray.innerHTML = "";
    prompt.value = "";
    refreshSend();
    if (state.phase === "ready") { state.phase = "idle"; setStep(1); }
  }

  async function typeInto(input, text) {
    const token = ++state.typeToken;
    input.value = "";
    refreshSend();
    for (let i = 1; i <= text.length; i++) {
      if (token !== state.typeToken) return;
      input.value = text.slice(0, i);
      await wait(16 + Math.random() * 22);
    }
    refreshSend();
  }

  function refreshSend() {
    const can = !busy() && (state.pending || prompt.value.trim());
    sendBtn.disabled = !can;
    sendBtn.classList.toggle("nudge", !!(state.pending && !busy()));
  }
  prompt.addEventListener("input", () => { state.typeToken++; refreshSend(); });

  /* ---------- Chat ---------- */
  function agentShell() {
    const m = document.createElement("div");
    m.className = "msg agent";
    m.innerHTML = '<span class="agent-ava"><svg class="ico"><use href="#i-spark"/></svg></span><div class="body"></div>';
    log.appendChild(m);
    return m;
  }

  function scrollToMsg(m) {
    const target = Math.min(log.scrollHeight - log.clientHeight, m.offsetTop - 12);
    log.scrollTo({ top: Math.max(target, log.scrollTop), behavior: reduceMotion ? "auto" : "smooth" });
  }

  function stream(body, html) {
    body.innerHTML = html;
    let i = 0;
    const step = 22;
    const walk = (node) => {
      for (const child of Array.from(node.childNodes)) {
        if (child.nodeType === 3) {
          const parts = child.textContent.split(/(\s+)/);
          const frag = document.createDocumentFragment();
          for (const part of parts) {
            if (!part) continue;
            if (/^\s+$/.test(part)) { frag.appendChild(document.createTextNode(part)); continue; }
            const s = document.createElement("span");
            s.className = "w";
            s.style.animationDelay = i++ * step + "ms";
            s.textContent = part;
            frag.appendChild(s);
          }
          child.replaceWith(frag);
        } else if (child.nodeType === 1) {
          if (child.tagName === "PRE") {
            child.classList.add("w");
            child.style.animationDelay = i * step + "ms";
            i += 12;
          } else {
            walk(child);
          }
        }
      }
    };
    walk(body);
    return wait(i * step + 350);
  }

  async function agentSay(html, { think = 900 } = {}) {
    const m = agentShell();
    const body = $(".body", m);
    body.innerHTML = '<span class="typing"><i></i><i></i><i></i></span>';
    scrollToMsg(m);
    await wait(think);
    const done = stream(body, html);
    requestAnimationFrame(() => scrollToMsg(m));
    await done;
    return m;
  }

  compose.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (sendBtn.disabled) return;
    state.typeToken++;
    const text = prompt.value.trim();
    const cap = state.pending;
    state.pending = null;
    tray.innerHTML = "";
    prompt.value = "";
    state.phase = "answering";
    screen.classList.add("busy");
    refreshSend();

    // User message
    const um = document.createElement("div");
    um.className = "msg user";
    if (cap) {
      const shots = document.createElement("div");
      shots.className = "shots";
      const big = cap.views.length === 1;
      const avail = Math.min(320, log.clientWidth * 0.92 - 8);
      const w = big ? Math.min(240, avail) : Math.floor((avail - 6) / 2);
      cap.views.forEach((v) => {
        const wrap = document.createElement("div");
        wrap.className = "shot";
        const h = big ? Math.round(w / Math.max(0.6, Math.min(2.2, v.region.w / v.region.h))) : Math.round(w / ASPECT);
        wrap.appendChild(makeViewFor(cap.scene, v.region, w, h, v.marks));
        const tag = document.createElement("span");
        tag.className = "tag"; tag.textContent = v.tag;
        wrap.appendChild(tag);
        shots.appendChild(wrap);
      });
      um.appendChild(shots);
    }
    if (text) {
      const b = document.createElement("div");
      b.className = "bubble"; b.textContent = text;
      um.appendChild(b);
    }
    log.appendChild(um);
    scrollToMsg(um);
    setStep(4);

    // Agent reply
    let html;
    if (!cap) {
      html = `<p>I'd love to help, but I can't see anything yet. Press <strong>Start pointing</strong> and highlight something on the screen, and it'll show up right here.</p>`;
    } else {
      const sc = SCENES[cap.scene];
      html = cap.spot === "full" ? sc.full : cap.spot === "miss" ? sc.miss : sc.spots[cap.spot] || sc.miss;
    }
    $$(".again", log).forEach((b) => b.remove());
    const am = await agentSay(html, { think: 700 + Math.random() * 500 });

    const again = document.createElement("button");
    again.type = "button";
    again.className = "again";
    again.innerHTML = '<svg class="ico"><use href="#i-reticle"/></svg>Point at something else';
    again.addEventListener("click", () => { again.remove(); arm(); });
    $(".body", am).appendChild(again);
    scrollToMsg(am);

    state.phase = "idle";
    screen.classList.remove("busy");
    refreshSend();
    setStep(1);
  });

  // Views for a scene that may no longer be active (user switched scenes before sending).
  function makeViewFor(sceneName, region, w, h, marks) {
    const prev = state.scene;
    if (sceneName === prev) return makeView(region, w, h, marks);
    state.scene = sceneName;
    const v = makeView(region, w, h, marks);
    state.scene = prev;
    return v;
  }

  /* ---------- Keyboard ---------- */
  document.addEventListener("keydown", (e) => {
    if (e.ctrlKey && e.altKey && (e.code === "KeyA" || e.code === "KeyS")) {
      e.preventDefault();
      if (busy()) return;
      setMode(e.code === "KeyA" ? "point" : "capture");
      const r = screen.getBoundingClientRect();
      if (r.bottom < 80 || r.top > innerHeight - 80) {
        demo.scrollIntoView({ behavior: reduceMotion ? "auto" : "smooth", block: "start" });
      }
      arm();
      return;
    }
    if (e.key === "Escape" && (state.phase === "armed" || state.phase === "noting")) {
      e.preventDefault();
      cancel();
    }
  });

  /* ---------- Welcome message when the demo first comes into view ---------- */
  let greeted = false;
  new IntersectionObserver((entries, obs) => {
    if (greeted || !entries.some((e) => e.isIntersecting)) return;
    greeted = true;
    obs.disconnect();
    setTimeout(() => agentSay(WELCOME, { think: 700 }), 400);
  }, { threshold: 0.35 }).observe($(".stage"));
})();
