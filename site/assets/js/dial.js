// The landing illustration is an eight-position preview of the demo's Work desktop.
import { APPS } from './demo.js';
import { iconUrl } from './icons.js';

export function initDial(dial) {
  const apps = Object.entries(APPS).filter(([, app]) => app.desk === 0);
  const total = apps.length;
  const span = 360 / total;
  const point = (angle, radius) => {
    const a = angle * Math.PI / 180;
    return [250 + Math.sin(a) * radius, 250 - Math.cos(a) * radius];
  };
  const arc = (r, degrees) => `M${point(-degrees, r)} A${r} ${r} 0 0 1 ${point(degrees, r)}`;
  const slice = (r) => `${arc(r, span / 2 - 0.6)} L${point(span / 2 - 1.2, 101)}
    A101 101 0 0 0 ${point(1.2 - span / 2, 101)} Z`;

  const sectors = dial.querySelector('[data-sectors]');
  const aim = dial.querySelector('[data-aim]');
  const icons = dial.querySelector('.app-icons');
  sectors.innerHTML = apps.map((_, i) =>
    `<path d="${slice(215)}" transform="rotate(${span * i} 250 250)" fill="url(#glass)" stroke="#a8bad2" stroke-opacity=".32"/>`
  ).join('');
  aim.innerHTML = `<path d="${slice(227)}" fill="url(#lit)" stroke="#ff9b65"/>
    <path d="${arc(228, span / 2 - 0.65)}" stroke="#ff945e" stroke-width="4" fill="none"/>
    <path d="M244 5h12l-6 8z" fill="#ffb486"/>`;
  const images = apps.map(([key], i) => {
    const [x, y] = point(i * span, 158);
    const img = document.createElement('img');
    img.alt = '';
    img.src = iconUrl(key);
    img.style.left = x / 5 + '%';
    img.style.top = y / 5 + '%';
    icons.append(img);
    return img;
  });

  let depth, index;
  let rotation = span;
  function select(i) {
    if (i === index) return;
    const { name, title } = apps[i][1];
    if (index != null) {
      images[index].classList.remove('active');
      rotation += ((i - index + total * 1.5) % total - total / 2) * span;
    }
    index = i;
    depth?.select(i);
    images[i].classList.add('active');
    aim.style.transform = `rotate(${rotation}deg)`;
    dial.querySelector('[data-app-name]').textContent = name;
    dial.querySelector('[data-app-title]').textContent = title;
    dial.querySelector('[data-position]').textContent = [i + 1, total].map(n => String(n).padStart(2, '0')).join(' / ');
    dial.setAttribute('aria-valuemax', total);
    dial.setAttribute('aria-valuenow', i + 1);
    dial.setAttribute('aria-valuetext', name + ', ' + title);
  }
  select(1);

  function aimAt(event) {
    const box = dial.getBoundingClientRect();
    const dx = event.clientX - box.left - box.width / 2;
    const dy = event.clientY - box.top - box.height / 2;
    depth?.tilt(dx / box.width, dy / box.height);
    const distance = Math.hypot(dx, dy) / box.width;
    if (distance < 0.19 || distance > 0.49) return;
    select((Math.round(Math.atan2(dx, -dy) * 180 / Math.PI / span) + total) % total);
  }
  dial.addEventListener('pointermove', aimAt);
  dial.addEventListener('pointerdown', aimAt);
  dial.addEventListener('pointerleave', () => depth?.tilt(0, 0));
  dial.addEventListener('keydown', (e) => {
    const next = { ArrowRight: index + 1, ArrowUp: index + 1, ArrowLeft: index - 1, ArrowDown: index - 1, Home: 0, End: total - 1 };
    if (!Object.hasOwn(next, e.key)) return;
    e.preventDefault();
    select((next[e.key] + total) % total);
  });

  // The SVG slider stays fully functional while loading or when graphics are unavailable.
  const motion = matchMedia('(prefers-reduced-motion: reduce)');
  const canvas = document.createElement('canvas');
  canvas.setAttribute('aria-hidden', 'true');
  function fallback() {
    depth?.dispose();
    depth = null;
    canvas.remove();
    dial.classList.remove('has-depth');
    for (const img of images) img.style.removeProperty('translate');
  }
  async function enhance() {
    if (motion.matches || navigator.connection?.saveData) return fallback();
    if (depth) return;
    try {
      const context = canvas.getContext('webgl2', { alpha: true, antialias: true });
      if (!context || context.isContextLost()) return;
      const { createWheel } = await import('./dial-3d.js');
      if (motion.matches || depth || context.isContextLost()) return;
      icons.before(canvas);
      depth = createWheel(dial, context, images, index);
    } catch {
      fallback();
    }
  }
  motion.addEventListener('change', enhance);
  canvas.addEventListener('webglcontextlost', (event) => { event.preventDefault(); fallback(); });
  canvas.addEventListener('webglcontextrestored', enhance);
  enhance();
}
