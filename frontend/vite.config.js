import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

const frontendDebugBuild = process.env.ZERF_FRONTEND_DEBUG_BUILD === "true";

// Since Svelte 5.62 the compiler reports the whole pre-runes syntax as
// deprecated: `$:` statements, `export let`, `on:` and `class:` directives,
// slots and more. Every component of this app is written in that syntax, so
// these notices announce a migration that is still to come. They do not point
// at a mistake, and a component cannot shed them one at a time. All of their
// codes end in `_deprecated`, which is what this check goes by.
function isSyntaxDeprecationNotice(warning) {
  return (
    typeof warning.code === "string" && warning.code.endsWith("_deprecated")
  );
}

export default defineConfig({
  plugins: [
    svelte({
      // Every compiler warning fails the build and the tests, so none can
      // pile up unnoticed. Only the deprecation notices described above are
      // let through, until the app moves to runes mode as a whole.
      onwarn(warning) {
        if (isSyntaxDeprecationNotice(warning)) return;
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
