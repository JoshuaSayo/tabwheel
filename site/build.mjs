import { cp, copyFile } from 'node:fs/promises';
import { build } from 'esbuild';

for (const entry of ['index.html', '404.html', 'robots.txt', 'sitemap.xml', 'assets']) {
  await cp(entry, 'dist/' + entry, { recursive: true });
}

// Only the optional 3D view needs a bundle. The rest of the site stays plain HTML, CSS and JS.
await build({
  entryPoints: ['assets/js/dial-3d.js'],
  outfile: 'dist/assets/js/dial-3d.js',
  format: 'esm',
  target: 'es2020',
  bundle: true,
  minify: true,
  legalComments: 'inline',
  logLevel: 'info',
});
await copyFile('node_modules/three/LICENSE', 'dist/assets/js/THREE-LICENSE.txt');
