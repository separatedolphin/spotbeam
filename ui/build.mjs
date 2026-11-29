import * as esbuild from 'esbuild';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const outHtmlPath = path.resolve(__dirname, '../plugin/ui/context-panel.html');

const css = fs.readFileSync(path.join(__dirname, 'src/styles.css'), 'utf8');
const template = fs.readFileSync(path.join(__dirname, 'src/template.html'), 'utf8');

const result = await esbuild.build({
  entryPoints: [path.join(__dirname, 'src/app.ts')],
  bundle: true,
  platform: 'browser',
  format: 'iife',
  target: ['es2020'],
  minify: true,
  write: false,
});

const js = result.outputFiles[0].text;
// Prevent accidental </script> termination in inlined JS
const safeJs = js.replace(/<\/script/gi, '<\\/script');

// Use function replacers so $-patterns ($&, $', $`, $$) in minified JS are never expanded!
const html = template
  .replace('/*__SPOTBEAM_CSS__*/', () => css)
  .replace('/*__SPOTBEAM_JS__*/', () => safeJs);

// Verify the final inlined <script> parses cleanly as valid JavaScript.
const match = html.match(/<script>([\s\S]*)<\/script>/);
if (!match) {
  throw new Error('Failed to locate inlined <script> block in built HTML.');
}
new Function(match[1]);

fs.mkdirSync(path.dirname(outHtmlPath), { recursive: true });
fs.writeFileSync(outHtmlPath, html, 'utf8');
console.log(`Built ${outHtmlPath} (${(Buffer.byteLength(html, 'utf8') / 1024).toFixed(1)} KiB) — syntax verified`);
