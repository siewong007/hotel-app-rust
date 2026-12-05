/// <reference types="vite/client" />

interface AppVersionManifestGlobal {
  version: string;
  commit: string | null;
  buildId: string;
  builtAt: string;
}

declare const __APP_VERSION_MANIFEST__: AppVersionManifestGlobal | undefined;
