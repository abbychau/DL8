// Assemble the static site into web/dist:
//  - copies src/index.html, src/app.js and brand assets
//  - copies real screenshots from ../docs so the page always shows the current app
// The minified stylesheet (dist/app.css) is produced by `npm run build:css` afterwards.
import {
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  readdirSync,
  rmSync,
  statSync,
} from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const webDir = resolve(here, '..');
const repoRoot = resolve(webDir, '..');
const srcDir = join(webDir, 'src');
const distDir = join(webDir, 'dist');
const docsDir = join(repoRoot, 'docs');

const SHOTS = [
  'main.png',
  'main-completed.png',
  'main-error.png',
  'main-bt.png',
  'main-en.png',
  'main-ja.png',
  'main-zhcn.png',
  'add-download.png',
  'add-advanced.png',
  'add-mirrors.png',
  'options.png',
  'options-en.png',
  'options-ja.png',
  'options-integration.png',
  'properties.png',
  'context-menu.png',
  'floating.png',
  'tray-menu.png',
  'about.png',
];

rmSync(distDir, { recursive: true, force: true });
mkdirSync(join(distDir, 'assets', 'shots'), { recursive: true });
mkdirSync(join(distDir, 'assets', 'brand'), { recursive: true });

copyFileSync(join(srcDir, 'index.html'), join(distDir, 'index.html'));
copyFileSync(join(srcDir, 'app.js'), join(distDir, 'app.js'));
cpSync(join(srcDir, 'assets', 'brand'), join(distDir, 'assets', 'brand'), {
  recursive: true,
});

for (const name of SHOTS) {
  const from = join(docsDir, name);
  if (!existsSync(from)) {
    throw new Error(`Missing screenshot: ${from}`);
  }
  copyFileSync(from, join(distDir, 'assets', 'shots', name));
}

function totalBytes(dir) {
  let sum = 0;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, entry.name);
    sum += entry.isDirectory() ? totalBytes(p) : statSync(p).size;
  }
  return sum;
}

console.log(
  `[build] copied ${SHOTS.length} screenshots + brand assets → dist/ (${(totalBytes(distDir) / 1024).toFixed(0)} KB before CSS)`
);
