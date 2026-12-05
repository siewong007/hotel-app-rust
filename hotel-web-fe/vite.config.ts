import { defineConfig, loadEnv, type Plugin, type ProxyOptions } from 'vite';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import react, { reactCompilerPreset } from '@vitejs/plugin-react';
import babel from '@rolldown/plugin-babel';
import { tanstackRouter } from '@tanstack/router-plugin/vite';
import { isGuestDocumentPath } from './src/guest/guestDocumentPaths.ts';

const TAURI_MODES = new Set(['tauri', 'desktop']);
const DEFAULT_BACKEND_TARGET = 'http://127.0.0.1:3030';
// All domain API endpoints are served under `/api` on the backend; only these
// prefixes are forwarded so every other path falls through to the SPA (e.g.
// deep-links like `/bookings/123`). `/uploads`, `/health`, and `/ws` stay at the
// backend root for static assets + healthchecks.
//
// KEEP IN SYNC: the desktop sidecar CORS allow-list lives in
// hotel-desktop/src-tauri/src/commands.rs (ALLOWED_ORIGINS env assembly). New
// top-level API prefixes must also be merged in
// hotel-app-be/src/routes/mod.rs::create_router. See .claude/rules/00-diagnosis.md Leak #3.
// '/hotel.' covers the Connect/gRPC-Web service paths (e.g.
// /hotel.rooms.v1.RoomService/ListRooms) — gRPC lives at the router root, not
// under /api. The trailing dot keeps it from swallowing /hotel-doc pages etc.
const PROXY_PREFIXES = ['/api', '/uploads', '/health', '/ws', '/hotel.'];

// The landing's weather (salim-inn/src/atmosphere/weather.ts): MET Norway's
// forecast for the hotel. nginx.conf serves it in production from a cache that
// follows MET's Expires; in dev it goes straight to MET. KEEP IN SYNC with
// nginx.conf's `location = /salim-inn/weather.json` (path and User-Agent: MET's
// terms ask for one that identifies the site).
const WEATHER_PATH = '/salim-inn/weather.json';
const MET_PATH = '/weatherapi/locationforecast/2.0/compact?lat=2.2655&lon=111.8625';
const MET_USER_AGENT = 'SalimInn/1.0 https://saliminn.my';

function guestHtmlFallback(): Plugin {
  const rewrite = (url: string | undefined): string | undefined => {
    if (!url) return url;
    const [path, query] = url.split('?');
    if (!path || path.includes('.') || path.startsWith('/@') || path.startsWith('/src') || path.startsWith('/node_modules')) {
      return url;
    }
    if (path === '/guest.html' || !isGuestDocumentPath(path)) return url;
    return query ? `/guest.html?${query}` : '/guest.html';
  };
  const middleware = (req: { url?: string }, _res: unknown, next: () => void) => {
    const nextUrl = rewrite(req.url);
    if (nextUrl) req.url = nextUrl;
    next();
  };
  return {
    name: 'guest-html-fallback',
    configureServer(server) {
      server.middlewares.use(middleware);
    },
    configurePreviewServer(server) {
      server.middlewares.use(middleware);
    },
  };
}

// The Salim Inn landing page (salim-inn/index.html) paints its poster before
// the film loads; its one stylesheet (~9 kB) was the only request between the
// HTML and that paint. Inlined, the first paint needs the HTML alone
// (Lighthouse mobile: render-blocking, est. 900 ms). nginx's CSP allows inline
// styles (style-src 'unsafe-inline'); scripts stay external.
function inlineLandingCss(): Plugin {
  return {
    name: 'salim-inn-inline-css',
    apply: 'build',
    enforce: 'post',
    generateBundle(_options, bundle) {
      const page = bundle['salim-inn/index.html'];
      if (!page || page.type !== 'asset') return;
      page.source = String(page.source).replace(/<link rel="stylesheet"[^>]*?href="\/(assets\/[^"]+\.css)"[^>]*>/g, (tag, file: string) => {
        const css = bundle[file];
        return css && css.type === 'asset' ? `<style>${String(css.source)}</style>` : tag;
      });
    },
  };
}

interface VersionManifest {
  version: string;
  commit: string | null;
  buildId: string;
  builtAt: string;
}

function readPackageVersion(): string {
  const pkgRaw = readFileSync(resolve(import.meta.dirname, 'package.json'), 'utf8');
  const parsed = JSON.parse(pkgRaw) as { version?: unknown };
  return typeof parsed.version === 'string' && parsed.version.trim()
    ? parsed.version.trim()
    : '0.0.0';
}

function sanitizeCommit(raw: string | undefined): string | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  if (!/^[0-9a-zA-Z_-]+$/.test(trimmed)) return null;
  return trimmed.slice(0, 12);
}

function resolveVersionManifest(
  env: Record<string, string>,
  command: 'serve' | 'build',
): VersionManifest {
  const version = readPackageVersion();
  let commit = sanitizeCommit(env.VITE_APP_COMMIT || process.env.VITE_APP_COMMIT);
  if (!commit && command === 'build') {
    try {
      const stdout = execFileSync('git', ['rev-parse', '--short=12', 'HEAD'], {
        cwd: import.meta.dirname,
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'ignore'],
      });
      commit = sanitizeCommit(stdout);
    } catch {
      commit = null;
    }
  }
  const builtAt =
    (env.VITE_APP_BUILT_AT || process.env.VITE_APP_BUILT_AT || '').trim() ||
    new Date().toISOString();
  const buildId =
    command === 'serve'
      ? `${version}+dev`
      : commit
        ? `${version}+${commit}`
        : `${version}+${builtAt}`;

  return {
    version,
    commit,
    buildId,
    builtAt,
  };
}

function appVersionManifest(manifest: VersionManifest): Plugin {
  const serialized = `${JSON.stringify(manifest, null, 2)}\n`;
  return {
    name: 'app-version-manifest',
    generateBundle() {
      this.emitFile({
        type: 'asset',
        fileName: 'version.json',
        source: serialized,
      });
    },
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const path = (req.url ?? '').split('?')[0];
        if (req.method === 'GET' && path === '/version.json') {
          res.statusCode = 200;
          res.setHeader('Content-Type', 'application/json; charset=utf-8');
          res.setHeader('Cache-Control', 'no-cache, no-store, must-revalidate');
          res.end(serialized);
          return;
        }
        next();
      });
    },
    configurePreviewServer(server) {
      server.middlewares.use((req, res, next) => {
        const path = (req.url ?? '').split('?')[0];
        if (path === '/version.json') {
          res.setHeader('Cache-Control', 'no-cache, no-store, must-revalidate');
        }
        next();
      });
    },
  };
}

export default defineConfig(({ mode, command }) => {
  const env = loadEnv(mode, process.cwd(), 'VITE_');
  const isTauri = TAURI_MODES.has(mode);
  const isProductionBuild = command === 'build' && mode !== 'development';
  const versionManifest = resolveVersionManifest(env, command);
  // A local Docker backend normally listens on 3030. Allow developers whose
  // port is already occupied (for example by an older container) to direct
  // Vite at the backend they actually started without changing source.
  const backendTarget = env.VITE_BACKEND_TARGET || env.VITE_API_URL || DEFAULT_BACKEND_TARGET;
  const proxy: Record<string, ProxyOptions> = Object.fromEntries(PROXY_PREFIXES.map((path) => [
    path,
    { target: backendTarget, ws: path === '/api' || path === '/ws' },
  ]));
  proxy[WEATHER_PATH] = { target: 'https://api.met.no', changeOrigin: true, rewrite: () => MET_PATH, headers: { 'User-Agent': MET_USER_AGENT } };

  return {
    define: {
      __APP_VERSION_MANIFEST__: JSON.stringify(versionManifest),
    },
    plugins: [
      guestHtmlFallback(),
      appVersionManifest(versionManifest),
      ...(isTauri ? [] : [inlineLandingCss()]),
      // Must come before React plugin to inject the generated route tree before TSX transform
      tanstackRouter({
        target: 'react',
        autoCodeSplitting: true,
        routesDirectory: './src/routes',
        generatedRouteTree: './src/routeTree.gen.ts',
      }),
      react(),
      babel({
        // The React Compiler only needs application source. Keeping standalone
        // JavaScript experiences out of this pass avoids Babel's 500 KB code
        // generator fallback without changing how Vite serves or bundles them.
        // Only the React app. salim-inn/src is the landing film and must not
        // go through the React compiler.
        include: /[/\\]hotel-web-fe[/\\]src[/\\].*\.[jt]sx?$/,
        presets: [reactCompilerPreset()],
      }),
    ],
    // Preserve console output from sibling tools (e.g. Tauri's Rust compiler) during dev
    clearScreen: false,
    // Allow Tauri-injected env vars in addition to the standard VITE_ prefix
    envPrefix: ['VITE_', 'TAURI_ENV_'],
    server: {
      port: 3000,
      // host/strictPort are passed via CLI in start:tauri so they only apply there
      // In tauri mode, the runtime rewrites API URLs to the dynamic backend port,
      // so the proxy is unused. Web dev relies on the proxy to reach the backend.
      proxy: isTauri ? undefined : proxy,
      watch: {
        ignored: ['**/src-tauri/**'],
      },
    },
    build: {
      // Targets supported by the Tauri webview on all platforms
      // Safari reports unsupported syntax in an ES module as a generic module
      // import failure. Keep the web and desktop bundles compatible with the
      // oldest supported WebKit runtime instead of leaving web builds at the
      // broader ES2020 target.
      target: isTauri ? ['es2021', 'chrome105', 'safari13'] : ['es2020', 'safari13'],
      // Source maps help debug Tauri debug builds; off for production web bundles
      sourcemap: isTauri && (command === 'serve' || env.VITE_DEBUG_SOURCEMAP === 'true') ? 'inline' : false,
      // Mark @tauri-apps/api/* as external in all builds. The desktop runtime code
      // accesses window.__TAURI_INTERNALS__ directly instead of importing the npm
      // package, so these externals are only a safety net against accidental imports.
      rolldownOptions: {
        input: {
          app: resolve(import.meta.dirname, 'index.html'),
          guest: resolve(import.meta.dirname, 'guest.html'),
          salimInn: resolve(import.meta.dirname, 'salim-inn/index.html'),
        },
        external: (id: string) => id === '@tauri-apps/api' || id.startsWith('@tauri-apps/api/'),
        // Strip console/debugger statements from production output only; dev
        // server and dev builds keep them for debugging. This project's default
        // minifier is Rolldown's built-in oxc-based minifier (not esbuild), so
        // the drop config lives under output.minify.compress, not build.esbuild.
        output: isProductionBuild
          ? {
              minify: {
                compress: {
                  dropConsole: true,
                  dropDebugger: true,
                },
              },
            }
          : undefined,
      },
    },
  };
});
