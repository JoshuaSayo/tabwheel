const releases = 'https://github.com/JoshuaSayo/tabwheel/releases';
// Download Tracker notes the visitor's country, then redirects to the same GitHub file.
const tracker = 'https://download-tracker-sooty.vercel.app/dl/tabwheel';
const files = { windows: 'TabWheel.exe', linux: 'TabWheel-linux-x86_64.tar.gz' };

// Match the exact asset and tag so the checksum and link still agree after a new release.
export function releaseAsset(release, platform) {
  const name = files[platform];
  const tag = release?.tag_name;
  if (!name || typeof tag !== 'string' || !/^v\d+\.\d+\.\d+$/.test(tag) || !Array.isArray(release.assets)) return null;
  const asset = release.assets.find((file) => file?.name === name);
  const url = `${releases}/download/${tag}/${name}`;
  if (asset?.browser_download_url !== url || !Number.isSafeInteger(asset.size) || asset.size <= 0) return null;
  const digest = /^sha256:([0-9a-f]{64})$/i.exec(asset.digest || '');
  return {
    url, size: asset.size,
    tracked: `${tracker}/${tag}/${name}`, checksum: digest?.[1].toLowerCase(),
    latest: `${releases}/latest/download/${name}`,
    notes: `${releases}/tag/${tag}`,
  };
}

// Which app file a link downloads, so the site can count downloads per platform.
export function downloadPlatform(href) {
  let url;
  try { url = new URL(href); } catch { return null; }
  if (url.origin !== 'https://github.com') return null;
  const path = url.pathname;
  if (!path.startsWith('/JoshuaSayo/tabwheel/releases/')) return null;
  for (const [platform, name] of Object.entries(files)) {
    if (path === `/JoshuaSayo/tabwheel/releases/latest/download/${name}`
      || new RegExp(`^/JoshuaSayo/tabwheel/releases/download/v\\d+\\.\\d+\\.\\d+/${name.replace(/\./g, '\\.')}$`).test(path)) {
      return platform;
    }
  }
  return null;
}
