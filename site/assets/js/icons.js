// App icons for the demo's made-up apps. Plain SVG strings (48x48), used both in the page and on the wheel canvas.

const tile = (id, a, b) => `
  <defs>
    <linearGradient id="${id}" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient>
    <linearGradient id="${id}h" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".28"/><stop offset=".5" stop-color="#fff" stop-opacity="0"/></linearGradient>
  </defs>
  <rect x="3" y="3" width="42" height="42" rx="11" fill="url(#${id})"/>
  <rect x="3" y="3" width="42" height="42" rx="11" fill="url(#${id}h)"/>
  <rect x="3.5" y="3.5" width="41" height="41" rx="10.5" fill="none" stroke="#fff" stroke-opacity=".18"/>`;

const svg = (body) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" width="96" height="96">${body}</svg>`;

export const ICONS = {
  orbit: svg(`${tile('o', '#5B8CFF', '#7B3DFF')}
    <circle cx="24" cy="24" r="8.5" fill="#EAF0FF"/>
    <circle cx="21" cy="21" r="3" fill="#fff" opacity=".9"/>
    <ellipse cx="24" cy="24" rx="16" ry="5.5" fill="none" stroke="#fff" stroke-width="2.4" transform="rotate(-22 24 24)" stroke-dasharray="40 6 30 100"/>`),
  forge: svg(`${tile('f', '#14C7B4', '#0B5E78')}
    <path d="M18 16.5 10.5 24 18 31.5M30 16.5 37.5 24 30 31.5" fill="none" stroke="#fff" stroke-width="3.4" stroke-linecap="round" stroke-linejoin="round"/>
    <path d="M26.5 14.5 21.5 33.5" stroke="#B9FFF4" stroke-width="3" stroke-linecap="round"/>`),
  pulse: svg(`${tile('p', '#FF6F91', '#E11D48')}
    <rect x="11" y="20" width="4.2" height="10" rx="2.1" fill="#fff"/>
    <rect x="17.6" y="13" width="4.2" height="22" rx="2.1" fill="#fff"/>
    <rect x="24.2" y="17" width="4.2" height="15" rx="2.1" fill="#fff"/>
    <rect x="30.8" y="11" width="4.2" height="26" rx="2.1" fill="#fff"/>
    <rect x="37" y="21" width="2.6" height="7" rx="1.3" fill="#fff" opacity=".7"/>`),
  relay: svg(`${tile('r', '#7C8BFF', '#4338CA')}
    <path d="M12 15.5a4 4 0 0 1 4-4h16a4 4 0 0 1 4 4v12a4 4 0 0 1-4 4H21l-6.5 5.2V31.5H16a4 4 0 0 1-4-4z" fill="#fff"/>
    <circle cx="18.5" cy="21.5" r="2.1" fill="#4F46E5"/><circle cx="24" cy="21.5" r="2.1" fill="#4F46E5"/><circle cx="29.5" cy="21.5" r="2.1" fill="#4F46E5"/>`),
  vault: svg(`${tile('v', '#FFD25E', '#F59E0B')}
    <path d="M10 16a3 3 0 0 1 3-3h7.2l3.3 3.6H35a3 3 0 0 1 3 3V33a3 3 0 0 1-3 3H13a3 3 0 0 1-3-3z" fill="#8A4B00" opacity=".55"/>
    <path d="M10 20.5a3 3 0 0 1 3-3h22a3 3 0 0 1 3 3V33a3 3 0 0 1-3 3H13a3 3 0 0 1-3-3z" fill="#FFF4D6"/>`),
  shell: svg(`${tile('s', '#2A3242', '#0B0E14')}
    <path d="M13 17.5 20 24l-7 6.5" fill="none" stroke="#4ADE80" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round"/>
    <path d="M23.5 31h11" stroke="#4ADE80" stroke-width="3.2" stroke-linecap="round"/>`),
  quill: svg(`${tile('q', '#FFE892', '#F2B705')}
    <rect x="12" y="13" width="20" height="23" rx="3" fill="#FFFBEA"/>
    <path d="M16 19h12M16 23.5h12M16 28h8" stroke="#B88A00" stroke-width="2" stroke-linecap="round"/>
    <path d="m29 32 8.5-12.5 3 2L32 34l-3.6 1.3z" fill="#5B3A00"/>`),
  prism: svg(`${tile('pr', '#2B2560', '#120F2E')}
    <path d="M7 27.5h11" stroke="#fff" stroke-width="2.2" stroke-linecap="round"/>
    <path d="M24 13 33 33H15z" fill="#fff" fill-opacity=".14" stroke="#fff" stroke-width="2" stroke-linejoin="round"/>
    <path d="M28.5 25 41 20.5" stroke="#FF5D5D" stroke-width="2.2" stroke-linecap="round"/>
    <path d="M29.5 27 41.5 25.5" stroke="#FFD34D" stroke-width="2.2" stroke-linecap="round"/>
    <path d="M30 29 41 30.5" stroke="#4ADE80" stroke-width="2.2" stroke-linecap="round"/>
    <path d="M30.5 31 40.5 35.5" stroke="#60A5FA" stroke-width="2.2" stroke-linecap="round"/>`),
  arcade: svg(`${tile('a', '#B26BFF', '#6D28D9')}
    <path d="M15.5 17h17a6.5 6.5 0 0 1 6.3 5l1.5 7a4 4 0 0 1-6.9 3.4L31 30H17l-2.4 2.4a4 4 0 0 1-6.9-3.4l1.5-7a6.5 6.5 0 0 1 6.3-5z" fill="#fff"/>
    <path d="M17 21.5v6M14 24.5h6" stroke="#6D28D9" stroke-width="2.2" stroke-linecap="round"/>
    <circle cx="30" cy="22.5" r="1.8" fill="#6D28D9"/><circle cx="33.5" cy="26" r="1.8" fill="#6D28D9"/>`),
  voxel: svg(`${tile('x', '#4BE3A8', '#047857')}
    <path d="M24 11.5 35 17.5v13L24 36.5 13 30.5v-13z" fill="#ECFFF6"/>
    <path d="M24 11.5 35 17.5 24 23.5 13 17.5z" fill="#fff"/>
    <path d="M24 23.5v13L13 30.5v-13z" fill="#A7F3D0"/>
    <path d="M24 23.5v13l11-6v-13z" fill="#6EE7B7"/>`),
  stream: svg(`${tile('st', '#FB5875', '#9F1239')}
    <rect x="10" y="14" width="28" height="20" rx="5" fill="#fff"/>
    <path d="m21 19 8.5 5-8.5 5z" fill="#BE123C"/>`),
};

export const iconUrl = (key) => 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(ICONS[key]);
