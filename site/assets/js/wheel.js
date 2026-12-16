// A faithful browser port of TabWheel's WheelControl.cs: same geometry, colours, easing and animation maths.
// Everything is immediate-mode: call update(dt, dx, dy) then draw(ctx, cx, cy, k) every frame.
// Units are the app's DIPs (the real wheel has Radius 250); k scales DIPs to canvas pixels.

const UI_FONT = '"Segoe UI Variable Display","Segoe UI",Inter,system-ui,sans-serif';
const UI_TEXT = '"Segoe UI Variable Text","Segoe UI",Inter,system-ui,sans-serif';
const MAX_SLOTS = 16;

export const easeOutCubic = (t) => 1 - Math.pow(1 - t, 3);
export const easeOutBack = (t) => {
  const c1 = 1.70158, c3 = c1 + 1;
  return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
};

const rad = (deg) => (deg * Math.PI) / 180;
// Angle in degrees clockwise from 12 o'clock -> canvas angle.
const canvasAngle = (deg) => rad(deg - 90);
const polar = (r, deg) => [Math.sin(rad(deg)) * r, -Math.cos(rad(deg)) * r];

function hexToRgb(hex) {
  const m = hex.replace('#', '');
  return [parseInt(m.slice(0, 2), 16), parseInt(m.slice(2, 4), 16), parseInt(m.slice(4, 6), 16)];
}
const rgba = ([r, g, b], a) => `rgba(${r},${g},${b},${a})`;

export class Wheel {
  constructor({ accent = '#4FA3FF', radius = 250 } = {}) {
    this.items = [];
    this.selected = -1;
    this.tab = 0;
    this.tabNames = ['APPS', 'PINNED'];
    this.showScreenBadges = false;
    this.emptyText = '';
    this.radius = radius;
    this.openProgress = 0;
    this.hover = new Float64Array(MAX_SLOTS);
    this.hlAngle = 0;
    this.hlSnap = true;
    this.lastMouseSlot = -1;
    this.toast = null;
    this.toastTime = 0;
    this.onSelectionChanged = null;
    this.needsDraw = true; // set whenever the picture changes; the caller clears it after drawing
    this.cache = { key: '', under: null, over: null }; // pre-drawn static rings (see drawCached)
    this.setAccent(accent);
  }

  setAccent(hex) {
    this.accentHex = hex;
    this.accent = hexToRgb(hex);
  }

  get openEase() { return easeOutCubic(this.openProgress); }
  get pageSize() { return this.items.length <= 10 ? Math.max(this.items.length, 1) : 8; }
  get slots() { return this.items.length <= 10 ? Math.max(this.items.length, 4) : 8; }
  get page() { return this.selected < 0 ? 0 : Math.floor(this.selected / this.pageSize); }
  get pageCount() { return Math.max(1, Math.ceil(this.items.length / this.pageSize)); }
  get selectedItem() { return this.selected >= 0 && this.selected < this.items.length ? this.items[this.selected] : null; }

  reset(items, selected) {
    this.openProgress = 0;
    this.toast = null;
    this.setItems(items, selected);
  }

  setItems(items, selected) {
    this.items = items;
    this.selected = items.length === 0 ? -1 : Math.min(Math.max(selected, 0), items.length - 1);
    this.hover.fill(0);
    this.hlSnap = true;
    this.lastMouseSlot = -1;
    this.needsDraw = true;
  }

  changed() { this.needsDraw = true; if (this.onSelectionChanged) this.onSelectionChanged(this.selectedItem); }

  step(dir) {
    if (this.items.length === 0) return;
    const oldPage = this.page;
    const n = this.items.length;
    this.selected = (((this.selected + dir) % n) + n) % n;
    if (this.page !== oldPage) { this.hlSnap = true; this.hover.fill(0); }
    this.changed();
  }

  changePage(dir) {
    if (this.pageCount <= 1) return;
    const pc = this.pageCount;
    const p = (((this.page + dir) % pc) + pc) % pc;
    this.selected = Math.min(p * this.pageSize, this.items.length - 1);
    this.hlSnap = true;
    this.hover.fill(0);
    this.changed();
  }

  showToast(text) { this.toast = text; this.toastTime = 1.6; this.needsDraw = true; }

  /** Advance animations. dx/dy: cursor offset from the wheel centre in DIPs. */
  update(dt, dx, dy, deadzone = 26) {
    this.openProgress = Math.min(1, this.openProgress + dt / 0.16);
    const n = this.slots;
    const span = 360 / n;

    if (dx * dx + dy * dy <= deadzone * deadzone) {
      this.lastMouseSlot = -1;
    } else if (this.items.length > 0) {
      let a = (Math.atan2(dx, -dy) * 180) / Math.PI;
      if (a < 0) a += 360;
      const slot = Math.floor(((a + span / 2) % 360) / span);
      if (slot !== this.lastMouseSlot) {
        this.lastMouseSlot = slot;
        const idx = this.page * this.pageSize + slot;
        if (slot < this.pageSize && idx < this.items.length && idx !== this.selected) {
          this.selected = idx;
          this.changed();
        }
      }
    }

    // Same smoothing as the app. Values that have (almost) arrived snap, so an idle wheel stops redrawing.
    let moving = this.openProgress < 1 || this.toast != null;
    const sel = this.selected < 0 ? -1 : this.selected - this.page * this.pageSize;
    const k = 1 - Math.exp(-dt * 22);
    for (let i = 0; i < n && i < MAX_SLOTS; i++) {
      const goal = i === sel ? 1 : 0, d = goal - this.hover[i];
      if (Math.abs(d) < 0.002) this.hover[i] = goal;
      else { this.hover[i] += d * k; moving = true; }
    }

    if (sel >= 0) {
      const target = sel * span;
      if (this.hlSnap) { this.hlAngle = target; this.hlSnap = false; moving = true; }
      else {
        const d = ((target - this.hlAngle + 540) % 360) - 180; // shortest way round
        if (Math.abs(d) < 0.05) this.hlAngle = target;
        else {
          this.hlAngle += d * (1 - Math.exp(-dt * 30));
          this.hlAngle = ((this.hlAngle % 360) + 360) % 360;
          moving = true;
        }
      }
    }

    if (this.toast != null && (this.toastTime -= dt) <= 0) this.toast = null;
    if (moving) this.needsDraw = true;
  }

  /** Draw centred at (cx, cy) in canvas pixels; k = canvas pixels per DIP. */
  draw(ctx, cx, cy, k = 1) {
    const e = this.openEase;
    const scale = 0.86 + 0.14 * easeOutBack(this.openProgress);
    const R = this.radius, r = this.radius * 0.42;
    const n = this.slots;
    const span = 360 / n;
    const page = this.page;
    const sel = this.selected < 0 ? -1 : this.selected - page * this.pageSize;
    const A = this.accent;

    const res = Math.round(Math.abs(ctx.getTransform().a) * k * 1000) / 1000; // device pixels per DIP at full size
    ctx.save();
    ctx.translate(cx, cy);
    ctx.scale(k * scale, k * scale);
    ctx.globalAlpha = e;

    // The shadow, discs and separators never change while the wheel is open, so they're drawn once into
    // two bitmaps (under and over the highlight) and blitted each frame.
    this.drawCached(ctx, res, 'under');

    // Highlighted wedge: slides between slices and pops out past the rim.
    if (sel >= 0) {
      const pop = 14 * e;
      const R1 = R + pop;
      const a0 = this.hlAngle - span / 2 + 0.5, a1 = this.hlAngle + span / 2 - 0.5;
      const g = ctx.createRadialGradient(0, 0, 0, 0, 0, R1);
      g.addColorStop(r / R1, rgba(A, 0x10 / 255));
      g.addColorStop(0.78, rgba(A, 0x50 / 255));
      g.addColorStop(1, rgba(A, 0xc8 / 255));
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(0, 0, R1, canvasAngle(a0), canvasAngle(a1));
      ctx.arc(0, 0, r + 2, canvasAngle(a1), canvasAngle(a0), true);
      ctx.closePath();
      ctx.fill();
      ctx.strokeStyle = rgba(A, 1);
      ctx.lineWidth = 3;
      ctx.lineCap = 'round';
      ctx.beginPath(); ctx.arc(0, 0, R1, canvasAngle(a0 + 1), canvasAngle(a1 - 1)); ctx.stroke();
      ctx.lineCap = 'butt';
    }

    this.drawCached(ctx, res, 'over');

    // Icons + "n/total" labels.
    ctx.textAlign = 'center';
    ctx.textBaseline = 'top';
    for (let i = 0; i < n; i++) {
      const idx = page * this.pageSize + i;
      const a = i * span;
      if (i >= this.pageSize || idx >= this.items.length) {
        const [gx, gy] = polar((r + R) / 2, a);
        ctx.fillStyle = 'rgba(255,255,255,0.133)';
        ctx.beginPath(); ctx.arc(gx, gy, 2.5, 0, Math.PI * 2); ctx.fill();
        continue;
      }
      const item = this.items[idx];
      const hv = i < MAX_SLOTS ? this.hover[i] : 0;
      const [px, py] = polar((r + R) / 2 + hv * 8, a);
      const size = 38 + hv * 12;
      ctx.save();
      ctx.globalAlpha = e * (0.6 + 0.4 * hv);
      const ix = px - size / 2, iy = py - size / 2 - 6;
      if (item.icon && item.icon.complete !== false) {
        ctx.drawImage(item.icon, ix, iy, size, size);
      } else {
        ctx.fillStyle = rgba(A, 0x90 / 255);
        roundRect(ctx, ix, iy, size, size, size * 0.22); ctx.fill();
        ctx.fillStyle = '#fff';
        ctx.font = `700 ${size * 0.5}px ${UI_FONT}`;
        ctx.textBaseline = 'middle';
        ctx.fillText((item.name || '?')[0].toUpperCase(), px, iy + size / 2);
        ctx.textBaseline = 'top';
      }
      if (this.showScreenBadges && item.screen > 0) this.drawBadge(ctx, ix + size, iy + size, item.screen);
      ctx.font = `400 9.5px ${UI_TEXT}`;
      ctx.fillStyle = hv > 0.5 ? '#fff' : 'rgba(255,255,255,0.44)';
      ctx.fillText(`${idx + 1}/${this.items.length}`, px, iy + size + 3);
      ctx.restore();
    }

    // Centre: app name, window title, tabs.
    const textW = r * 2 - 44;
    const s = this.selectedItem;
    if (s) {
      ctx.font = `600 19px ${UI_FONT}`;
      ctx.fillStyle = '#fff';
      ctx.fillText(fit(ctx, s.name, textW), 0, -40);
      ctx.font = `400 11.5px ${UI_TEXT}`;
      ctx.fillStyle = 'rgba(255,255,255,0.63)';
      ctx.fillText(fit(ctx, s.subtitle, textW), 0, -13);
    } else if (this.emptyText) {
      ctx.font = `400 12px ${UI_TEXT}`;
      ctx.fillStyle = 'rgba(255,255,255,0.63)';
      wrap(ctx, this.emptyText, textW, 3).forEach((line, i) => ctx.fillText(line, 0, -36 + i * 16));
    }

    this.drawTabs(ctx, r);

    if (this.pageCount > 1) {
      const dotsW = (this.pageCount - 1) * 10;
      for (let i = 0; i < this.pageCount; i++) {
        ctx.fillStyle = i === page ? '#fff' : 'rgba(255,255,255,0.44)';
        ctx.beginPath(); ctx.arc(-dotsW / 2 + i * 10, 62, 2.2, 0, Math.PI * 2); ctx.fill();
      }
    }

    if (this.toast != null) {
      ctx.save();
      ctx.globalAlpha = e * Math.min(1, this.toastTime / 0.3);
      ctx.font = `600 11px ${UI_FONT}`;
      ctx.fillStyle = rgba(A, 1);
      ctx.fillText(fit(ctx, this.toast, textW), 0, -66);
      ctx.restore();
    }

    ctx.restore();
  }

  /** Blit one of the two static layers, re-rendering them if the slot count or resolution changed. */
  drawCached(ctx, res, which) {
    const R = this.radius, n = this.slots, ext = R + 72;
    const key = n + ':' + res.toFixed(3);
    if (this.cache.key !== key) {
      this.cache = { key, under: this.renderStatic(res, ext, 'under'), over: this.renderStatic(res, ext, 'over') };
    }
    ctx.drawImage(this.cache[which], -ext, -ext, ext * 2, ext * 2);
  }

  renderStatic(res, ext, which) {
    const R = this.radius, r = R * 0.42, n = this.slots, span = 360 / n;
    const c = document.createElement('canvas');
    c.width = c.height = Math.ceil(ext * 2 * res);
    const g = c.getContext('2d');
    g.setTransform(c.width / (ext * 2), 0, 0, c.width / (ext * 2), c.width / 2, c.width / 2);
    if (which === 'under') {
      // Drop shadow and base disc.
      const sh = g.createRadialGradient(0, 0, 0, 0, 0, R + 70);
      sh.addColorStop(0, 'rgba(0,0,0,0.565)');
      sh.addColorStop(0.8, 'rgba(0,0,0,0.44)');
      sh.addColorStop(1, 'rgba(0,0,0,0)');
      g.fillStyle = sh;
      g.beginPath(); g.arc(0, 0, R + 70, 0, Math.PI * 2); g.fill();
      g.fillStyle = 'rgba(21,22,26,0.925)';
      g.strokeStyle = 'rgba(255,255,255,0.22)';
      g.lineWidth = 1;
      g.beginPath(); g.arc(0, 0, R, 0, Math.PI * 2); g.fill(); g.stroke();
    } else {
      // Slice separators and the inner disc.
      g.strokeStyle = 'rgba(255,255,255,0.118)';
      g.lineWidth = 1;
      for (let i = 0; i < n; i++) {
        const a = i * span - span / 2;
        const [x0, y0] = polar(r, a), [x1, y1] = polar(R, a);
        g.beginPath(); g.moveTo(x0, y0); g.lineTo(x1, y1); g.stroke();
      }
      g.fillStyle = 'rgba(14,15,18,0.957)';
      g.strokeStyle = 'rgba(255,255,255,0.141)';
      g.beginPath(); g.arc(0, 0, r, 0, Math.PI * 2); g.fill(); g.stroke();
    }
    return c;
  }

  drawTabs(ctx, r) {
    const y = 24;
    const names = this.tabNames;
    const n = names.length;
    if (n === 0) return;
    ctx.font = `700 9.5px ${UI_FONT}`;
    const labels = names.map(shortLabel);
    const widths = labels.map((l) => ctx.measureText(l).width);
    const gap = 12;
    const total = widths.reduce((a, b) => a + b, 0) + gap * (n - 1);
    const h = 13;
    const dy = 24 + h;
    const room = 2 * Math.sqrt(Math.max(0, r * r - dy * dy)) - 50;
    let left, right;
    ctx.textAlign = 'left';
    if (total <= room) {
      let x = -total / 2;
      left = x;
      for (let i = 0; i < n; i++) {
        ctx.fillStyle = i === this.tab ? '#fff' : 'rgba(255,255,255,0.44)';
        ctx.fillText(labels[i], x, y);
        if (i === this.tab) {
          ctx.fillStyle = rgba(this.accent, 1);
          roundRect(ctx, x, y + h + 3, widths[i], 2, 1); ctx.fill();
        }
        x += widths[i] + gap;
      }
      right = x - gap;
    } else {
      const w = widths[this.tab];
      left = -w / 2; right = w / 2;
      ctx.fillStyle = '#fff';
      ctx.fillText(labels[this.tab], left, y);
      ctx.fillStyle = rgba(this.accent, 1);
      roundRect(ctx, left, y + h + 3, w, 2, 1); ctx.fill();
      const dotsW = (n - 1) * 8;
      for (let i = 0; i < n; i++) {
        ctx.fillStyle = i === this.tab ? '#fff' : 'rgba(255,255,255,0.44)';
        ctx.beginPath(); ctx.arc(-dotsW / 2 + i * 8, y + h + 13, 1.8, 0, Math.PI * 2); ctx.fill();
      }
    }
    ctx.textAlign = 'center';
    drawKey(ctx, 'Q', left - 17, y + h / 2);
    drawKey(ctx, 'E', right + 17, y + h / 2);
  }

  drawBadge(ctx, x, y, screen) {
    const cx = x - 2, cy = y - 2;
    ctx.fillStyle = 'rgba(28,30,36,0.94)';
    ctx.strokeStyle = rgba(this.accent, 1);
    ctx.lineWidth = 1.2;
    ctx.beginPath(); ctx.arc(cx, cy, 7, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
    ctx.fillStyle = '#fff';
    ctx.font = `700 8.5px ${UI_FONT}`;
    ctx.textBaseline = 'middle';
    ctx.fillText(String(screen), cx, cy + 0.5);
    ctx.textBaseline = 'top';
  }
}

function drawKey(ctx, key, cx, cy) {
  ctx.strokeStyle = 'rgba(255,255,255,0.333)';
  ctx.lineWidth = 1;
  roundRect(ctx, cx - 8, cy - 8, 16, 16, 3.5); ctx.stroke();
  ctx.fillStyle = 'rgba(255,255,255,0.44)';
  ctx.font = `700 9px ${UI_FONT}`;
  ctx.textBaseline = 'middle';
  ctx.fillText(key, cx, cy + 0.5);
  ctx.textBaseline = 'top';
}

function shortLabel(name) {
  name = name.toUpperCase();
  return name.length <= 12 ? name : name.slice(0, 11) + '…';
}

function roundRect(ctx, x, y, w, h, r) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.closePath();
}

function fit(ctx, text, maxW) {
  text = text || '';
  if (ctx.measureText(text).width <= maxW) return text;
  let lo = 0, hi = text.length;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (ctx.measureText(text.slice(0, mid) + '…').width <= maxW) lo = mid; else hi = mid - 1;
  }
  return text.slice(0, lo) + '…';
}

function wrap(ctx, text, maxW, maxLines) {
  const words = text.split(/\s+/);
  const lines = [];
  let line = '';
  for (const w of words) {
    const t = line ? line + ' ' + w : w;
    if (ctx.measureText(t).width > maxW && line) { lines.push(line); line = w; } else line = t;
  }
  if (line) lines.push(line);
  if (lines.length > maxLines) { lines.length = maxLines; lines[maxLines - 1] = fit(ctx, lines[maxLines - 1] + '…', maxW); }
  return lines;
}
