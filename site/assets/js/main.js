import { initDemo } from './demo.js';
import { initDial } from './dial.js';
import { Sounds } from './sounds.js';
import { downloadPlatform, releaseAsset } from './release.js';

const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

initDial(document.querySelector('.dial'));

const menu = document.querySelector('.menu');
const navigation = document.getElementById('navigation');
function setMenu(open) {
  menu.setAttribute('aria-expanded', String(open));
  navigation.classList.toggle('expanded', open);
  if (open) navigation.querySelector('a').focus({ preventScroll: true });
}
menu.addEventListener('click', () => setMenu(menu.getAttribute('aria-expanded') !== 'true'));
function dismissMenu(e) {
  if (navigation.classList.contains('expanded') && !menu.contains(e.target)) setMenu(false);
}
document.addEventListener('click', dismissMenu);
document.addEventListener('focusin', (e) => { if (!navigation.contains(e.target)) dismissMenu(e); });
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && navigation.classList.contains('expanded')) {
    setMenu(false);
    menu.focus();
  }
});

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
const fmtSize = (b) => (b >= 1e6 ? `${(b / 1e6).toFixed(1)} MB` : `${Math.round(b / 1e3)} KB`);
const verify = document.getElementById('verify');
document.querySelectorAll('a[href="#verify"]').forEach((link) => {
  link.addEventListener('click', () => {
    if (verify) verify.open = true;
    if (toast && !toast.hidden) hideToast();
  });
});
if (verify && location.hash === '#verify') verify.open = true;
fetch('https://api.github.com/repos/JoshuaSayo/tabwheel/releases/latest', { headers: { Accept: 'application/vnd.github+json' } })
  .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
  .then((rel) => {
    const exe = releaseAsset(rel, 'windows');
    const linux = releaseAsset(rel, 'linux');
    if (!exe && !linux) return;
    document.querySelectorAll('[data-release-version]').forEach((el) => { el.textContent = rel.tag_name; });
    const date = new Date(rel.published_at);
    if (!isNaN(date)) {
      document.querySelectorAll('[data-release-date]').forEach((el) => {
        el.textContent = 'Released ' + date.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
      });
    }
    if (exe) {
      document.querySelectorAll('[data-release-size]').forEach((el) => { el.textContent = `${fmtSize(exe.size)} · Windows 10 & 11, 64-bit`; });
    }
    if (linux) {
      document.querySelectorAll('[data-release-size-linux]').forEach((el) => { el.textContent = `Linux: ${fmtSize(linux.size)} · 64-bit, X11 sessions`; });
    }
    for (const [platform, file] of Object.entries({ windows: exe, linux })) {
      if (!file) continue;
      document.querySelectorAll(`a[href="${file.latest}"]`).forEach((link) => { link.href = file.tracked; });
      const row = verify?.querySelector(`[data-verify="${platform}"]`);
      if (!row || !file.checksum) continue;
      row.querySelector('[data-verify-sum]').textContent = file.checksum;
      row.querySelector('[data-verify-vt]').href = `https://www.virustotal.com/gui/file/${file.checksum}`;
      row.hidden = false;
    }
    const notes = verify?.querySelector('[data-release-notes]');
    if (notes) notes.href = (exe || linux).notes;
  })
  .catch(() => { /* offline or rate-limited: keep the static text */ });

// ---------- download counts ----------
// Vercel Web Analytics is cookieless. Each click on a download link is recorded as a
// view of /download/windows or /download/linux, which gives downloads by country.
document.addEventListener('click', (e) => {
  const link = e.target.closest?.('a[href]');
  const platform = link && downloadPlatform(link.href);
  if (platform) window.va?.('pageview', { route: '/download/' + platform, path: '/download/' + platform });
});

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
  const data = { title: 'TabWheel', text: 'TabWheel is a free radial window switcher for Windows and Linux X11.', url: location.origin + '/' };
  try {
    if (navigator.share) { await navigator.share(data); return; }
    await navigator.clipboard.writeText(data.url);
    shareBtn.textContent = 'Link copied';
  } catch (error) {
    if (error.name !== 'AbortError') shareBtn.textContent = 'Copy the link from the address bar';
  }
});

// ---------- real footage: play while visible ----------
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
    if (video.paused) { userPaused = false; video.play().catch(setBtn); } else { userPaused = true; video.pause(); }
  });
  new IntersectionObserver(([e]) => {
    if (e.isIntersecting && !userPaused) { video.preload = 'auto'; video.play().catch(() => {}); }
    else if (!e.isIntersecting) video.pause();
  }, { threshold: 0.4 }).observe(video);
  setBtn();
}
