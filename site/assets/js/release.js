const releases = 'https://github.com/JoshuaSayo/tabwheel/releases';
// Only buttons with a country notice use Download Tracker.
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

// Pin both routes to the version whose checksum is displayed. Plain links stay on GitHub.
export function updateDownloadLinks(links, file) {
  for (const link of links) {
    if (link.href === file.latest) link.href = Object.hasOwn(link.dataset, 'countDownload') ? file.tracked : file.url;
  }
}
