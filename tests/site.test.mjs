import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { releaseAsset, updateDownloadLinks } from '../site/assets/js/release.js';
import { Wheel } from '../site/assets/js/wheel.js';

const asset = (name, digit) => ({
  name, size: 1234, digest: 'sha256:' + digit.repeat(64),
  browser_download_url: 'https://github.com/JoshuaSayo/tabwheel/releases/download/v1.2.3/' + name,
});

test('download links and full checksums use the right platform, filename and tag', () => {
  const windows = asset('TabWheel.exe', 'A');
  const linux = asset('TabWheel-linux-x86_64.tar.gz', 'b');
  const release = { tag_name: 'v1.2.3', assets: [asset('Installer.exe', 'c'), linux, windows] };
  assert.equal(releaseAsset(release, 'windows').checksum, 'a'.repeat(64));
  assert.equal(releaseAsset(release, 'linux').checksum, 'b'.repeat(64));
  assert.equal(releaseAsset(release, 'linux').url, linux.browser_download_url);
  assert.equal(releaseAsset(release, 'windows').tracked, 'https://download-tracker-sooty.vercel.app/dl/tabwheel/v1.2.3/TabWheel.exe');
  assert.equal(releaseAsset({ ...release, assets: [null, { ...linux, size: 0 }] }, 'linux'), null);
  assert.equal(releaseAsset({ ...release, tag_name: ['v1.2.3'] }, 'windows'), null);
  assert.equal(releaseAsset({ ...release, assets: [{ ...windows, browser_download_url: linux.browser_download_url }] }, 'windows'), null);
  windows.digest = 'sha256:short';
  assert.equal(releaseAsset(release, 'windows').checksum, undefined);
  release.tag_name = 'v1.2.4';
  assert.equal(releaseAsset(release, 'linux'), null);
  assert.equal(releaseAsset({}, 'windows'), null);
});

test('both platforms offer a direct GitHub link alongside the disclosed download counter', () => {
  const html = readFileSync(new URL('../site/index.html', import.meta.url), 'utf8');
  const choices = html.split('id="direct-downloads"')[1]?.split('</p>')[0] || '';
  const release = { tag_name: 'v1.2.3', assets: [asset('TabWheel.exe', 'a'), asset('TabWheel-linux-x86_64.tar.gz', 'b')] };
  for (const platform of ['windows', 'linux']) {
    const file = releaseAsset(release, platform);
    const links = [...html.matchAll(/<a\b[^>]*>/g)]
      .map(([tag]) => tag).filter((tag) => tag.includes(`href="${file.latest}"`));
    const counted = links.filter((tag) => tag.includes('data-count-download'));
    assert.ok(counted.length > 0, `no disclosed ${platform} download button`);
    assert.ok(links.some((tag) => choices.includes(tag) && !counted.includes(tag)), `no direct ${platform} download link`);
    for (const tag of counted) {
      const note = tag.match(/aria-describedby="([^"]+)"/)?.[1];
      assert.ok(note && html.split(`id="${note}"`)[1]?.split('</p>')[0].includes('country'), 'missing country notice');
    }
    const direct = { href: file.latest, dataset: {} };
    const button = { href: file.latest, dataset: { countDownload: '' } };
    updateDownloadLinks([button, direct], file);
    assert.equal(button.href, file.tracked);
    assert.equal(direct.href, file.url);
  }
});

test('a fresh flick can reselect a direction after keyboard navigation', () => {
  const w = new Wheel();
  w.reset([{}, {}, {}, {}], 0);
  w.update(0.01, 100, 0);
  w.step(1);
  w.update(0.01, 100, 0);
  assert.equal(w.selected, 2);
  w.update(0.01, 0, 0);
  w.update(0.01, 100, 0);
  assert.equal(w.selected, 1);
});
