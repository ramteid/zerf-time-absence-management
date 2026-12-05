import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

const frontendDebugBuild = process.env.ZERF_FRONTEND_DEBUG_BUILD === "true";

export default defineConfig({
  plugins: [
    svelte({
      onwarn(warning) {
        throw new Error(`Svelte warning [${warning.code}]: ${warning.message}`);
      },
    }),
  ],
  // Expose the debug-build flag to client code as a compile-time constant.
  // In a normal production build this is `false`, so any `if (__ZERF_DEBUG__)`
  // branch (e.g. the [app-debug]/[nav-debug] console logging) is stripped out
  // entirely by the minifier's dead-code elimination — no debug output and no
  // incidental disclosure of user ids / navigation paths in the browser console.
  define: {
    __ZERF_DEBUG__: JSON.stringify(frontendDebugBuild),
  },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    minify: frontendDebugBuild ? false : undefined,
    sourcemap: frontendDebugBuild,
    target: "es2018",
    rollupOptions: frontendDebugBuild
      ? {
          output: {
            entryFileNames: "assets/[name].js",
            chunkFileNames: "assets/[name].js",
          },
        }
      : undefined,
  },
  server: {
    port: 5173,
    proxy: {
      "/api": "http://127.0.0.1:3333",
      "/healthz": "http://127.0.0.1:3333",
    },
  },
  // Vitest runs in Node, where packages resolve to their server entry points
  // unless the "browser" condition is set (as the Svelte testing docs advise).
  // Since Svelte 5.60 a compiled component starts Svelte's DOM helpers through
  // an import that does nothing on the server entry, so without this every
  // component test fails with "invalid_bundler_config".
  resolve: process.env.VITEST ? { conditions: ["browser"] } : undefined,
  test: {
    environment: "jsdom",
    globals: true,
    include: ["src/**/*.test.{js,svelte}"],
    // Limit concurrent fork workers to avoid worker-startup timeouts in
    // resource-constrained environments (each fork spawns a full Node process
    // that must transform and initialise jsdom independently).
    maxForks: 4,
    coverage: {
      provider: "v8",
      reporter: ["text", "json-summary"],
      include: ["src/**/*.{js,svelte}"],
      exclude: ["src/**/*.test.{js,svelte}", "src/main.js"],
    },
  },
});
