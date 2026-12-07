import { initDemo } from './demo.js';
import { Sounds } from './sounds.js';

const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

// ---------- live demo ----------
const sounds = new Sounds();
const screen = document.querySelector('.screen');
if (screen) initDemo(screen, { sounds, live: document.querySelector('[data-live]'), reducedMotion });

const soundBtn = document.querySelector('[data-sound-toggle]');
soundBtn?.addEventListener('click', () => {
  sounds.enabled = !sounds.enabled;
  soundBtn.setAttribute('aria-pressed', String(sounds.enabled));
  soundBtn.textContent = sounds.enabled ? 'Sound on' : 'Sound off';
  if (sounds.enabled) { sounds.unlock(); sounds.tick(); }
});

// ---------- latest release (version, date, size) ----------
const fmtSize = (b) => (b >= 1e6 ? `${Math.round(b / 1e6)} MB` : `${Math.round(b / 1e3)} KB`);
fetch('https://api.github.com/repos/JoshuaSayo/tabwheel/releases/latest', { headers: { Accept: 'application/vnd.github+json' } })
  .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
  .then((rel) => {
    const exe = (rel.assets || []).find((a) => /\.exe$/i.test(a.name));
    document.querySelectorAll('[data-release-version]').forEach((el) => { el.textContent = rel.tag_name; });
    const date = new Date(rel.published_at);
    if (!isNaN(date)) {
      document.querySelectorAll('[data-release-date]').forEach((el) => {
        el.textContent = 'Released ' + date.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
      });
    }
    if (exe) {
      document.querySelectorAll('[data-release-size]').forEach((el) => { el.textContent = `${fmtSize(exe.size)} · Windows 10 & 11, 64-bit`; });
      // GitHub publishes each file's SHA-256; show it with a link to the VirusTotal scan of that exact file.
      const sum = /^sha256:([0-9a-f]{64})$/i.exec(exe.digest || '');
      const verify = document.querySelector('[data-verify]');
      if (sum && verify) {
        const hex = sum[1].toLowerCase();
        const code = verify.querySelector('[data-verify-sum]');
        code.textContent = `${hex.slice(0, 8)}…${hex.slice(-8)}`;
        code.title = hex;
        verify.querySelector('[data-verify-vt]').href = `https://www.virustotal.com/gui/file/${hex}`;
        verify.hidden = false;
      }
    }
    const linux = (rel.assets || []).find((a) => /linux.*\.tar\.gz$/i.test(a.name));
    if (linux) {
      document.querySelectorAll('[data-release-size-linux]').forEach((el) => { el.textContent = `Linux: ${fmtSize(linux.size)} · 64-bit, X11 sessions`; });
    }
  })
  .catch(() => { /* offline or rate-limited: keep the static text */ });

// ---------- download: show what happens next ----------
const toast = document.querySelector('[data-dl-toast]');
let toastTimer = 0;
document.querySelectorAll('[data-download]').forEach((a) => a.addEventListener('click', () => {
  if (!toast) return;
  toast.hidden = false;
  requestAnimationFrame(() => toast.classList.add('show'));
  clearTimeout(toastTimer);
  toastTimer = setTimeout(hideToast, 14000);
}));
function hideToast() { toast.classList.remove('show'); setTimeout(() => { toast.hidden = true; }, 250); }
document.querySelector('[data-dl-toast-x]')?.addEventListener('click', hideToast);

// ---------- phones: hand the link over to a PC ----------
const shareBtn = document.querySelector('[data-share]');
shareBtn?.addEventListener('click', async () => {
  const data = { title: 'TabWheel', text: 'TabWheel: Alt+Tab, but it\'s a weapon wheel. Free for Windows.', url: location.origin + '/' };
  try {
    if (navigator.share) { await navigator.share(data); return; }
    await navigator.clipboard.writeText(data.url);
    shareBtn.textContent = 'Link copied';
  } catch { /* share sheet dismissed */ }
});

// ---------- real footage: play while visible ----------
// Hide the section if its media isn't deployed (say, a preview built before the clip was added).
const footage = document.getElementById('footage');
if (footage) {
  fetch('/assets/media/footage-poster.jpg', { method: 'HEAD' })
    .then(r => { if (!r.ok) throw new Error(String(r.status)); })
    .catch(() => {
      footage.hidden = true;
      document.querySelectorAll('a[href="#footage"]').forEach(a => (a.closest('li') || a).setAttribute('hidden', ''));
    });
}
const video = document.querySelector('[data-footage]');
const vbtn = document.querySelector('[data-footage-toggle]');
if (video) {
  let userPaused = reducedMotion;
  const setBtn = () => {
    const playing = !video.paused;
    vbtn.classList.toggle('is-paused', !playing);
    vbtn.setAttribute('aria-label', playing ? 'Pause video' : 'Play video');
  };
  video.addEventListener('play', setBtn);
  video.addEventListener('pause', setBtn);
  vbtn.addEventListener('click', () => {
    if (video.paused) { userPaused = false; video.play(); } else { userPaused = true; video.pause(); }
  });
  new IntersectionObserver(([e]) => {
    if (e.isIntersecting && !userPaused) { video.preload = 'auto'; video.play().catch(() => {}); }
    else if (!e.isIntersecting) video.pause();
  }, { threshold: 0.4 }).observe(video);
  setBtn();
}

// ---------- reveal on scroll ----------
if (!reducedMotion && 'IntersectionObserver' in window) {
  const els = document.querySelectorAll('.section-head, .step, .feature, .trust-card, .stills figure, .footage, .dl-card, .kofi-card, .controls');
  els.forEach((el) => el.classList.add('reveal'));
  const io = new IntersectionObserver((entries) => {
    entries.forEach((e) => { if (e.isIntersecting) { e.target.classList.add('in'); io.unobserve(e.target); } });
  }, { rootMargin: '0px 0px -8% 0px' });
  els.forEach((el) => io.observe(el));
}
