import { test } from 'node:test';
import assert from 'node:assert/strict';
import { releaseAsset } from '../site/assets/js/release.js';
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

test('download clicks are counted for the right platform only', async () => {
  const { downloadPlatform } = await import('../site/assets/js/release.js');
  const base = 'https://github.com/JoshuaSayo/tabwheel/releases/';
  assert.equal(downloadPlatform(base + 'latest/download/TabWheel.exe'), 'windows');
  assert.equal(downloadPlatform(base + 'download/v0.5.0/TabWheel.exe'), 'windows');
  assert.equal(downloadPlatform(base + 'latest/download/TabWheel-linux-x86_64.tar.gz'), 'linux');
  assert.equal(downloadPlatform(base + 'download/v0.5.0/TabWheel-linux-x86_64.tar.gz'), 'linux');
  assert.equal(downloadPlatform(base + 'latest'), null);
  assert.equal(downloadPlatform(base + 'download/v0.5.0/TabWheelXexe'), null);
  assert.equal(downloadPlatform('https://example.com/JoshuaSayo/tabwheel/releases/latest/download/TabWheel.exe'), null);
  assert.equal(downloadPlatform('not a url'), null);
});
