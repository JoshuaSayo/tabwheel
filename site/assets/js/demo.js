// The interactive demo: a pretend desktop with made-up apps, and the real wheel (ported from WheelControl.cs) on top.
import { Wheel } from './wheel.js';
import { ICONS, iconUrl } from './icons.js';

const FLICK_RADIUS = 140; // DIPs, as in OverlayWindow.cs
const DEAD_ZONE = 26;

export const APPS = {
  orbit: { name: 'Orbit Browser', title: "TabWheel · Alt+Tab, but it's a weapon wheel", desk: 0, box: [140, 52, 800, 548] },
  forge: { name: 'Forge Code', title: 'WheelControl.cs · tabwheel', desk: 0, box: [380, 96, 780, 520] },
  relay: { name: 'Relay', title: '#general · 3 new messages', desk: 0, box: [70, 270, 540, 400] },
  pulse: { name: 'Pulse Music', title: 'Lo-fi beats to switch windows to', desk: 0, box: [850, 64, 360, 330] },
  vault: { name: 'Vault Files', title: 'Downloads', desk: 0, box: [600, 330, 560, 350] },
  shell: { name: 'Shell', title: 'PowerShell', desk: 0, box: [56, 80, 580, 320] },
  quill: { name: 'Quill Notes', title: 'ideas.md', desk: 0, box: [890, 250, 330, 420] },
  prism: { name: 'Prism Paint', title: 'banner-final-v2.png', desk: 0, box: [250, 170, 720, 480] },
  arcade: { name: 'Arcade', title: 'Library · 42 games', desk: 1, box: [120, 60, 780, 530] },
  voxel: { name: 'Voxel Quest', title: 'Chapter 3: The Long Tab', desk: 1, box: [330, 110, 840, 540] },
  stream: { name: 'Stream', title: 'Speedrun highlights', desk: 1, box: [850, 80, 380, 300] },
};
const DESKTOPS = ['Work', 'Play'];

const CONTENT = {
  orbit: `<div class="m-url"><span class="m-lock"></span>tabwheel.vercel.app</div>
    <div class="m-site"><div class="m-site-copy"><b></b><b></b><i></i><u></u></div><div class="m-site-wheel"></div></div>`,
  forge: `<div class="m-code"><ol>
    <li><s>// Mouse "flick": the direction picks the slice.</s></li>
    <li><k>double</k> a = Math.<f>Atan2</f>(dx, -dy) * <n>180</n> / Math.PI;</li>
    <li><k>if</k> (a &lt; <n>0</n>) a += <n>360</n>;</li>
    <li><k>int</k> slot = (<k>int</k>)(((a + span / <n>2</n>) % <n>360</n>) / span);</li>
    <li><k>if</k> (slot != _lastMouseSlot)</li>
    <li>{</li>
    <li>&nbsp;&nbsp;&nbsp;&nbsp;Selected = idx;</li>
    <li>&nbsp;&nbsp;&nbsp;&nbsp;SelectionChanged?.<f>Invoke</f>();</li>
    <li>}</li></ol></div>`,
  relay: `<div class="m-chat"><aside><p class="on"># general</p><p># design</p><p># random</p></aside>
    <div class="m-msgs"><p><b>mika</b>did you try the wheel yet?</p><p><b>deuswa</b>hold alt, flick, done</p><p><b>jun</b>ok this is way too satisfying</p></div></div>`,
  pulse: `<div class="m-music"><div class="m-art"></div><b>Lo-fi beats to switch windows to</b><span>The Tab Keys</span><div class="m-prog"><i></i></div></div>`,
  vault: `<div class="m-files">${['TabWheel.exe', 'screenshots', 'wallpapers', 'notes.txt', 'music', 'clips', 'resume.pdf', 'games'].map((n, i) => `<p><i class="${i === 0 ? 'exe' : i % 3 === 0 ? 'doc' : ''}"></i>${n}</p>`).join('')}</div>`,
  shell: `<div class="m-term"><p>PS C:\\&gt; .\\TabWheel.exe</p><p class="ok">TabWheel is running in the tray. Hold Alt and press Tab.</p><p>PS C:\\&gt; <span class="m-caret"></span></p></div>`,
  quill: `<div class="m-notes"><h5># TabWheel ideas</h5><p>[x] flick to switch</p><p>[x] click sounds</p><p>[x] a tab per desktop</p><p>[x] pin with P</p><p>[ ] world domination</p></div>`,
  prism: `<div class="m-paint"><i class="c1"></i><i class="c2"></i><i class="c3"></i><i class="c4"></i></div>`,
  arcade: `<div class="m-games">${['Neon Drift', 'Voxel Quest', 'Hexfall', 'Starlane', 'Deep Tab', 'Overclock'].map((n, i) => `<p class="g${i}"><span>${n}</span></p>`).join('')}</div>`,
  voxel: `<div class="m-voxel"><i class="sun"></i><i class="b1"></i><i class="b2"></i><i class="b3"></i><span class="hp">♥ ♥ ♥</span></div>`,
  stream: `<div class="m-stream"><div class="m-play"></div><div class="m-prog"><i></i></div></div>`,
};

// Drawing an SVG into a canvas re-rasterizes it every time, so each icon is drawn once into a small
// bitmap at the size the wheel needs, and the wheel draws those bitmaps.
function loadIcons(onReady) {
  const out = {};
  for (const key of Object.keys(ICONS)) {
    const img = new Image();
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = 1;
    canvas.complete = false; // the wheel draws a letter placeholder until the bitmap is ready
    const icon = { img, canvas, px: 0, want: 64 };
    img.onload = () => { rasterIcon(icon); onReady(); };
    img.src = iconUrl(key);
    out[key] = icon;
  }
  return out;
}
function rasterIcon(icon) {
  if (!icon.img.complete || !icon.img.naturalWidth || icon.px === icon.want) return;
  const c = icon.canvas;
  c.width = c.height = icon.want;
  c.getContext('2d').drawImage(icon.img, 0, 0, icon.want, icon.want);
  c.complete = true;
  icon.px = icon.want;
}

export function initDemo(root, { sounds, live, reducedMotion = false } = {}) {
  const icons = loadIcons(() => invalidate());
  const viewport = root.querySelector('.desk-viewport');
  const desks = root.querySelector('.desks');
  const canvas = root.querySelector('.wheel-canvas');
  const ctx = canvas.getContext('2d');
  const taskbar = root.querySelector('.taskbar-apps');
  const hud = root.querySelector('.demo-hud');
  const modeLabel = (root.closest('.monitor') || root).querySelector('.demo-mode');

  // ---------- desktop ----------
  const winEls = {};
  for (const [key, app] of Object.entries(APPS)) {
    const el = document.createElement('div');
    el.className = 'win';
    el.dataset.app = key;
    const [x, y, w, h] = app.box;
    el.style.cssText = `left:${x}px;top:${y}px;width:${w}px;height:${h}px`;
    el.innerHTML = `<div class="win-bar"><img alt="" src="${iconUrl(key)}"><span>${app.title}</span><em></em></div><div class="win-body m-${key}">${CONTENT[key]}</div>`;
    desks.children[app.desk].appendChild(el);
    winEls[key] = el;
  }

  const state = {
    mru: ['orbit', 'forge', 'relay', 'pulse', 'vault', 'shell', 'quill', 'prism', 'arcade', 'voxel', 'stream'],
    desk: 0,
    pinned: ['orbit', 'forge', 'pulse', 'arcade'],
    open: false,
    tab: 0,
    v: { x: 0, y: 0 },
  };

  const wheel = new Wheel({ accent: '#4FA3FF' });
  const tabNames = () => [...DESKTOPS, 'Pinned'];
  const itemFor = (key) => ({ key, name: APPS[key].name, subtitle: APPS[key].title, icon: icons[key].canvas });
  const itemsFor = (tab) => (tab < DESKTOPS.length
    ? state.mru.filter((k) => APPS[k].desk === tab)
    : state.pinned).map(itemFor);

  function layout() {
    const front = state.mru.find((k) => APPS[k].desk === state.desk);
    state.mru.forEach((k, i) => {
      winEls[k].style.zIndex = String(100 - i);
      winEls[k].classList.toggle('focused', k === front);
    });
    desks.style.transform = `translateX(${-state.desk * 50}%)`;
    const order = Object.keys(APPS).filter((k) => APPS[k].desk === state.desk);
    taskbar.innerHTML = order.map((k) => `<span class="${k === front ? 'on' : ''}"><img alt="" src="${iconUrl(k)}"></span>`).join('');
  }
  layout();

  function activate(key) {
    state.mru = [key, ...state.mru.filter((k) => k !== key)];
    const el = winEls[key];
    el.classList.remove('pop');
    void el.offsetWidth;
    el.classList.add('pop');
    layout();
  }

  // ---------- canvas sizing ----------
  let W = 0, H = 0, S = 0, dpr = 1, k = 1;
  function resize() {
    const r = root.getBoundingClientRect();
    W = r.width; H = r.height;
    dpr = Math.min(window.devicePixelRatio || 1, 2);
    // Fit the 1280x800 desktop over the screen (cover).
    const s = Math.max(W / 1280, H / 800);
    viewport.style.transform = `translate(-50%, -50%) scale(${s})`;
    // The real wheel is 250 DIPs on a ~1080px screen. In the small preview it's a bit larger so text stays
    // legible; in full screen it's the real size.
    const full = document.fullscreenElement === root;
    const R = full ? Math.min(250, Math.min(W, H) * 0.4) : Math.min(W, H) * (W < 600 ? 0.43 : 0.29);
    k = R / 250;
    // The canvas only covers the wheel and its shadow (plus room for the open bounce), not the whole screen.
    S = Math.ceil((250 + 74) * 2 * 1.03 * k);
    canvas.style.cssText = `inset:auto;left:${Math.round((W - S) / 2)}px;top:${Math.round((H - S) / 2)}px;width:${S}px;height:${S}px`;
    canvas.width = canvas.height = Math.round(S * dpr);
    const px = Math.ceil(50 * k * dpr); // largest icon is 50 DIPs (38 + hover pop)
    for (const icon of Object.values(icons)) { icon.want = px; rasterIcon(icon); }
    invalidate();
  }
  new ResizeObserver(resize).observe(root);

  // ---------- wheel open / close ----------
  const announce = (() => {
    let t = 0;
    return (text, now = false) => {
      clearTimeout(t);
      t = setTimeout(() => { live.textContent = text; }, now ? 0 : 250);
    };
  })();

  wheel.onSelectionChanged = (item) => {
    if (!state.open) return;
    sounds.tick();
    if (item) announce(`${item.name}, ${item.subtitle}. ${wheel.selected + 1} of ${wheel.items.length}.`);
  };

  function openWheel(reverse = false) {
    if (state.open) return;
    state.open = true;
    state.tab = state.desk;
    wheel.tabNames = tabNames();
    wheel.tab = state.tab;
    const items = itemsFor(state.tab);
    wheel.reset(items, items.length > 1 ? (reverse ? items.length - 1 : 1) : 0);
    wheel.emptyText = '';
    state.v.x = 0; state.v.y = 0;
    perf.n = 0; perf.sum = 0; perf.skip = 0.25;
    root.classList.add('is-open');
    sounds.open();
    const s = wheel.selectedItem;
    if (s) announce(`Wheel open. ${s.name}, ${s.subtitle}. ${wheel.selected + 1} of ${items.length}.`, true);
    start();
  }

  function closeWheel() {
    state.open = false;
    kbOpen = false;
    root.classList.remove('is-open');
    draw();
  }

  function commit() {
    if (!state.open) return;
    const item = wheel.selectedItem;
    closeWheel();
    if (!item) return;
    sounds.equip();
    const app = APPS[item.key];
    announce(`Switched to ${item.name}.`, true);
    if (app.desk !== state.desk) {
      state.desk = app.desk;
      layout();
      setTimeout(() => activate(item.key), reducedMotion ? 0 : 380);
    } else activate(item.key);
  }

  function cancel() {
    if (!state.open) return;
    closeWheel();
    announce('Closed without switching.', true);
  }

  function switchTab(dir) {
    if (!state.open) return;
    const n = tabNames().length;
    state.tab = (state.tab + dir + n) % n;
    wheel.tab = state.tab;
    const items = itemsFor(state.tab);
    wheel.emptyText = 'Nothing pinned yet. Select an app and press P to pin it.';
    wheel.setItems(items, 0);
    invalidate();
    sounds.tick();
    announce(`${tabNames()[state.tab]} tab.` + (wheel.selectedItem ? ` ${wheel.selectedItem.name}.` : ''));
  }

  function togglePin() {
    const item = wheel.selectedItem;
    if (!state.open || !item) return;
    if (state.pinned.includes(item.key)) {
      state.pinned = state.pinned.filter((k) => k !== item.key);
      wheel.showToast('Unpinned ' + item.name);
    } else {
      state.pinned = [...state.pinned, item.key];
      wheel.showToast('Pinned ' + item.name);
    }
    sounds.tick();
    if (state.tab === DESKTOPS.length) wheel.setItems(itemsFor(state.tab), Math.max(0, wheel.selected - 1));
  }

  // ---------- frame loop ----------
  // Input and animation update every frame; the canvas is only redrawn when the picture changes.
  let running = false, last = 0, visible = true, dirty = true;
  // If the blurred backdrop can't keep up on this machine, fall back to gray + dim without the blur.
  const perf = { n: 0, sum: 0, skip: 0 };
  function invalidate() { dirty = true; if (state.open) start(); }
  function start() {
    if (running || !visible) return;
    running = true;
    last = performance.now();
    requestAnimationFrame(frame);
  }
  function frame(now) {
    const dt = Math.min(Math.max((now - last) / 1000, 0), 0.05);
    last = now;
    if (attract.on) attract.step(dt);
    if (state.open) {
      wheel.update(dt, state.v.x, state.v.y, DEAD_ZONE);
      if (wheel.needsDraw || dirty) draw();
      if (perf.n < 40 && (perf.skip -= dt) < 0) {
        perf.sum += dt; perf.n++;
        if (perf.n === 40 && perf.sum / perf.n > 1 / 35) root.classList.add('lite');
      }
    }
    if (state.open || attract.on) requestAnimationFrame(frame);
    else running = false;
  }
  function draw() {
    dirty = false;
    wheel.needsDraw = false;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    if (!state.open) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    wheel.draw(ctx, Math.round(W / 2) - Math.round((W - S) / 2), Math.round(H / 2) - Math.round((H - S) / 2), k);
  }

  function nudge(dx, dy) {
    // Same as the app: the (hidden) cursor is kept inside FlickRadius so a flick back registers at once.
    let x = state.v.x + dx, y = state.v.y + dy;
    const len = Math.hypot(x, y);
    if (len > FLICK_RADIUS) { x *= FLICK_RADIUS / len; y *= FLICK_RADIUS / len; }
    state.v.x = x; state.v.y = y;
  }

  // ---------- HUD (key overlay) ----------
  const keyEl = (name) => hud.querySelector(`[data-key="${name}"]`);
  function hudKey(name, on) { const el = keyEl(name); if (el) el.classList.toggle('down', on); }
  function hudTap(name) { hudKey(name, true); setTimeout(() => hudKey(name, false), 140); }
  function hudMouse(angle) {
    const el = keyEl('mouse');
    if (!el) return;
    el.classList.toggle('down', angle != null);
    if (angle != null) el.style.setProperty('--a', angle + 'deg');
  }

  // ---------- attract mode (plays itself until someone takes over) ----------
  const slotAngle = (slot) => slot * (360 / wheel.slots);
  const attract = {
    on: false, i: 0, t: 0, anim: null,
    script: [
      ['wait', 1.0], ['alt', true], ['tab'], ['wait', 0.7],
      ['flick', 3, 0.22], ['wait', 0.5], ['sweep', 3, 6, 0.9], ['wait', 0.35], ['center', 0.14], ['flick', 2, 0.18], ['wait', 0.75],
      ['alt', false], ['wait', 1.6],
      ['alt', true], ['tab'], ['wait', 0.45], ['tab'], ['wait', 0.35], ['tab'], ['wait', 0.55], ['key', 'E'], ['wait', 0.8],
      ['flick', 1, 0.2], ['wait', 0.75], ['alt', false], ['wait', 2.0],
      ['alt', true], ['tab'], ['wait', 0.6], ['key', 'Q'], ['wait', 0.7], ['flick', 5, 0.2], ['wait', 0.7], ['alt', false], ['wait', 1.4],
    ],
    start() {
      if (reducedMotion || this.on) return;
      this.on = true; this.i = 0; this.t = 0; this.anim = null;
      root.classList.add('is-attract');
      modeLabel.textContent = 'Demo playing · press and hold to try it';
      start();
    },
    stop() {
      if (!this.on) return;
      this.on = false;
      root.classList.remove('is-attract');
      hud.querySelectorAll('.down').forEach((e) => e.classList.remove('down'));
      if (state.open) cancel();
      modeLabel.textContent = 'Your turn · press, flick, let go';
    },
    step(dt) {
      if (this.anim) {
        const a = this.anim;
        a.t = Math.min(a.dur, a.t + dt);
        const p = a.t / a.dur, e = p < 0.5 ? 2 * p * p : 1 - Math.pow(-2 * p + 2, 2) / 2;
        let x, y;
        if (a.kind === 'line') { x = a.x0 + (a.x1 - a.x0) * e; y = a.y0 + (a.y1 - a.y0) * e; }
        else { const ang = (a.a0 + (a.a1 - a.a0) * e) * Math.PI / 180; x = Math.sin(ang) * 100; y = -Math.cos(ang) * 100; }
        state.v.x = x; state.v.y = y;
        hudMouse(Math.hypot(x, y) > DEAD_ZONE ? Math.atan2(x, -y) * 180 / Math.PI : null);
        if (a.t >= a.dur) this.anim = null;
        return;
      }
      if (this.t > 0) { this.t -= dt; return; }
      const cmd = this.script[this.i];
      this.i = (this.i + 1) % this.script.length;
      const [op, a, b, c] = cmd;
      if (op === 'wait') this.t = a;
      else if (op === 'alt') { hudKey('alt', a); if (!a) { hudMouse(null); commit(); } }
      else if (op === 'tab') { hudTap('tab'); if (!state.open) openWheel(); else wheel.step(1); }
      else if (op === 'key') { hudTap(a.toLowerCase()); switchTab(a === 'E' ? 1 : -1); }
      else if (op === 'flick') {
        const ang = slotAngle(a), [x1, y1] = [Math.sin(ang * Math.PI / 180) * 100, -Math.cos(ang * Math.PI / 180) * 100];
        this.anim = { kind: 'line', x0: state.v.x, y0: state.v.y, x1, y1, t: 0, dur: b };
      } else if (op === 'sweep') this.anim = { kind: 'arc', a0: slotAngle(a), a1: slotAngle(b), t: 0, dur: c };
      else if (op === 'center') this.anim = { kind: 'line', x0: state.v.x, y0: state.v.y, x1: 0, y1: 0, t: 0, dur: a };
    },
  };

  let idleTimer = 0;
  function userActive() {
    sounds.unlock();
    attract.stop();
    clearTimeout(idleTimer);
    idleTimer = setTimeout(() => { if (!state.open && visible && document.activeElement !== root) attract.start(); }, 12000);
  }

  // ---------- pointer input ----------
  let ptr = null; // { id, x, y, t, type, opened, timer }
  let kbOpen = false, hoverPt = null; // wheel opened with Space: plain mouse movement steers it, like the app
  root.addEventListener('pointerdown', (e) => {
    if (e.target.closest('button')) return;
    if (e.button === 2) { if (state.open) { cancel(); e.preventDefault(); } return; }
    if (e.button !== 0 || ptr) return;
    userActive();
    ptr = { id: e.pointerId, x: e.clientX, y: e.clientY, t: performance.now(), type: e.pointerType, opened: false, timer: 0 };
    if (e.pointerType === 'touch') {
      // Hold briefly to open, so a normal swipe still scrolls the page.
      ptr.timer = setTimeout(() => { if (ptr) { ptr.opened = true; openWheel(); } }, 180);
    } else {
      e.preventDefault();
      root.setPointerCapture(e.pointerId);
      ptr.opened = true;
      openWheel();
    }
  });
  root.addEventListener('pointermove', (e) => {
    if (!ptr && e.pointerType === 'mouse') {
      if (kbOpen && state.open && hoverPt) nudge((e.clientX - hoverPt.x) / k, (e.clientY - hoverPt.y) / k);
      hoverPt = { x: e.clientX, y: e.clientY };
      return;
    }
    if (!ptr || e.pointerId !== ptr.id) return;
    const dx = e.clientX - ptr.x, dy = e.clientY - ptr.y;
    if (!ptr.opened) {
      if (Math.hypot(dx, dy) > 10) { clearTimeout(ptr.timer); ptr = null; }
      return;
    }
    ptr.x = e.clientX; ptr.y = e.clientY;
    nudge(dx / k, dy / k);
  });
  const end = (e, ok) => {
    if (!ptr || e.pointerId !== ptr.id) return;
    clearTimeout(ptr.timer);
    const wasOpen = ptr.opened, quick = performance.now() - ptr.t < 180;
    ptr = null;
    if (wasOpen) { if (ok) commit(); else cancel(); }
    else if (ok && quick && e.pointerType === 'touch') { openWheel(); commit(); } // quick tap = jump to the previous window
  };
  root.addEventListener('pointerup', (e) => end(e, true));
  root.addEventListener('pointerleave', (e) => { if (e.pointerType === 'mouse') hoverPt = null; });
  root.addEventListener('pointercancel', (e) => end(e, false));
  root.addEventListener('contextmenu', (e) => e.preventDefault());
  root.addEventListener('touchmove', (e) => { if (state.open) e.preventDefault(); }, { passive: false });
  root.addEventListener('wheel', (e) => { if (state.open) { e.preventDefault(); wheel.changePage(e.deltaY < 0 ? -1 : 1); } }, { passive: false });

  // ---------- keyboard input (focus the screen, hold Space as Alt) ----------
  root.addEventListener('keydown', (e) => {
    if (e.key === ' ' || e.code === 'Space') {
      e.preventDefault();
      if (!e.repeat && !state.open) { userActive(); hudKey('alt', true); openWheel(e.shiftKey); kbOpen = true; }
      return;
    }
    if (!state.open) return;
    const key = e.key.toLowerCase();
    const map = {
      tab: () => { hudTap('tab'); wheel.step(e.shiftKey ? -1 : 1); },
      arrowright: () => wheel.step(1), arrowdown: () => wheel.step(1),
      arrowleft: () => wheel.step(-1), arrowup: () => wheel.step(-1),
      q: () => { hudTap('q'); switchTab(-1); }, e: () => { hudTap('e'); switchTab(1); },
      p: () => togglePin(), enter: () => { hudKey('alt', false); commit(); }, escape: () => { hudKey('alt', false); cancel(); },
    };
    if (map[key]) { e.preventDefault(); userActive(); map[key](); invalidate(); }
  });
  root.addEventListener('keyup', (e) => {
    if (e.key === ' ' || e.code === 'Space') { e.preventDefault(); hudKey('alt', false); commit(); }
  });
  root.addEventListener('blur', () => { if (state.open && !ptr) cancel(); });
  // Keyboard users get a still demo to drive themselves (and moving content stops on request: WCAG 2.2.2).
  root.addEventListener('focus', () => { if (attract.on) { attract.stop(); clearTimeout(idleTimer); idleTimer = setTimeout(() => { if (!state.open && visible && document.activeElement !== root) attract.start(); }, 12000); } });

  // ---------- only animate while on screen ----------
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    if (visible) { if (!attract.on && !state.open && !ptr) attract.start(); start(); }
    else { attract.stop(); modeLabel.textContent = 'Press and hold to try it'; }
  }, { threshold: 0.35 }).observe(root);
  document.addEventListener('visibilitychange', () => { if (document.hidden) attract.stop(); });

  // ---------- full screen: the wheel at its real size over the whole screen ----------
  const wrap = root.closest('.demo-wrap') || document;
  const fsBtn = wrap.querySelector('[data-fullscreen]');
  if (fsBtn && document.fullscreenEnabled && root.requestFullscreen) {
    fsBtn.hidden = false;
    fsBtn.addEventListener('click', () => {
      userActive();
      root.requestFullscreen({ navigationUI: 'hide' }).then(() => root.focus({ preventScroll: true })).catch(() => {});
    });
    root.querySelector('[data-fullscreen-exit]')?.addEventListener('click', () => document.exitFullscreen().catch(() => {}));
    document.addEventListener('fullscreenchange', () => { if (state.open) cancel(); resize(); });
  }

  modeLabel.textContent = reducedMotion ? 'Press and hold to try it' : modeLabel.textContent;
  resize();
  return { wheel, attract };
}
