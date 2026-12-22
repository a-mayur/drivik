import { build } from 'esbuild';
import { cpSync, mkdirSync, rmSync } from 'node:fs';

rmSync('dist', { recursive: true, force: true });
mkdirSync('dist/fonts', { recursive: true });
await build({
  entryPoints: { app: 'src/main.ts' },
  bundle: true,
  minify: true,
  format: 'esm',
  target: 'es2022',
  outdir: 'dist',
  legalComments: 'eof',
});
await build({ entryPoints: { app: 'src/styles.css' }, bundle: true, minify: true, outdir: 'dist', external: ['/fonts/*', '/favicon.svg*'] });
cpSync('static/index.html', 'dist/index.html');
cpSync('static/favicon.svg', 'dist/favicon.svg');
cpSync('static/fonts/roboto-400.woff2', 'dist/fonts/roboto-400.woff2');
cpSync('static/fonts/roboto-500.woff2', 'dist/fonts/roboto-500.woff2');
