// The app's click sounds, synthesised the same way as Sounds.cs (no audio files), played with Web Audio.

const RATE = 44100;

function rng(seed) {
  let s = seed >>> 0 || 1;
  return () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296);
}

function makeTick() {
  const r = rng(7), n = Math.floor(RATE * 0.035), s = new Float32Array(n);
  let lp = 0;
  for (let i = 0; i < n; i++) {
    const t = i / RATE;
    lp += (r() * 2 - 1 - lp) * 0.55;
    const click = lp * Math.exp(-t / 0.0018) * 0.55;
    const ping = Math.sin(2 * Math.PI * 3900 * t) * Math.exp(-t / 0.0035) * 0.3;
    const body = Math.sin(2 * Math.PI * 1250 * t) * Math.exp(-t / 0.007) * 0.22;
    s[i] = click + ping + body;
  }
  return s;
}

function makeEquip() {
  const r = rng(11), n = Math.floor(RATE * 0.12), s = new Float32Array(n);
  let phase = 0, lp = 0;
  for (let i = 0; i < n; i++) {
    const t = i / RATE;
    const f = 110 + 260 * Math.exp(-t / 0.012);
    phase += (2 * Math.PI * f) / RATE;
    const thump = Math.sin(phase) * Math.exp(-t / 0.035) * 0.55;
    lp += (r() * 2 - 1 - lp) * 0.5;
    const c1 = lp * Math.exp(-t / 0.0022) * 0.5;
    const t2 = t - 0.028;
    const c2 = t2 >= 0 ? lp * Math.exp(-t2 / 0.003) * 0.4 + Math.sin(2 * Math.PI * 2600 * t2) * Math.exp(-t2 / 0.004) * 0.25 : 0;
    s[i] = thump + c1 + c2;
  }
  return s;
}

function makeOpen() {
  const r = rng(3), dur = 0.16, n = Math.floor(RATE * dur), s = new Float32Array(n);
  let lp1 = 0, lp2 = 0, phase = 0;
  for (let i = 0; i < n; i++) {
    const t = i / RATE, x = t / dur;
    const env = Math.pow(Math.sin(Math.PI * Math.min(1, x * 1.15)), 2);
    const k = 0.04 + 0.25 * x;
    lp1 += (r() * 2 - 1 - lp1) * k;
    lp2 += (lp1 - lp2) * k;
    phase += (2 * Math.PI * (260 + 520 * x)) / RATE;
    s[i] = (lp2 * 0.9 + Math.sin(phase) * 0.05) * env * 0.35;
  }
  return s;
}

export class Sounds {
  constructor() {
    this.enabled = true;
    this.ctx = null;
    this.buffers = null;
  }

  /** Must be called from a user gesture the first time. */
  unlock() {
    if (this.ctx) { if (this.ctx.state === 'suspended') this.ctx.resume(); return; }
    const AC = window.AudioContext || window.webkitAudioContext;
    if (!AC) return;
    this.ctx = new AC();
    const mk = (data) => {
      const b = this.ctx.createBuffer(1, data.length, RATE);
      b.copyToChannel ? b.copyToChannel(data, 0) : b.getChannelData(0).set(data);
      return b;
    };
    this.buffers = { tick: mk(makeTick()), equip: mk(makeEquip()), open: mk(makeOpen()) };
    this.gain = this.ctx.createGain();
    this.gain.gain.value = 0.6;
    this.gain.connect(this.ctx.destination);
  }

  play(name) {
    if (!this.enabled || !this.ctx || !this.buffers || this.ctx.state !== 'running') return;
    const src = this.ctx.createBufferSource();
    src.buffer = this.buffers[name];
    src.connect(this.gain);
    src.start();
  }

  tick() { this.play('tick'); }
  equip() { this.play('equip'); }
  open() { this.play('open'); }
}
