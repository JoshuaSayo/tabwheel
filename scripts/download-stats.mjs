// Prints GitHub download counts for every TabWheel release asset.
// These include every download: the website buttons, the GitHub page and the in-app updater.
// Countries come from Vercel Web Analytics (paths /download/windows and /download/linux).
// Usage: node scripts/download-stats.mjs (set GITHUB_TOKEN if you hit the rate limit)
const res = await fetch('https://api.github.com/repos/JoshuaSayo/tabwheel/releases?per_page=100', {
  headers: {
    Accept: 'application/vnd.github+json', 'User-Agent': 'tabwheel-download-stats',
    ...(process.env.GITHUB_TOKEN && { Authorization: 'Bearer ' + process.env.GITHUB_TOKEN }),
  },
});
if (!res.ok) throw new Error(`GitHub API: ${res.status} ${res.statusText}`);
const totals = {};
for (const release of await res.json()) {
  const counts = release.assets.map((a) => `${a.name} ${a.download_count}`);
  console.log(`${release.tag_name.padEnd(8)} ${counts.join(' · ') || 'no files'}`);
  for (const a of release.assets) totals[a.name] = (totals[a.name] || 0) + a.download_count;
}
const all = Object.values(totals).reduce((a, b) => a + b, 0);
console.log('\nAll releases:', Object.entries(totals).map(([n, c]) => `${n} ${c}`).join(' · '), `· total ${all}`);
