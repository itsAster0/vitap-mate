# admin/AGENTS.md

The Vitap Mate Admin Dashboard (Svelte 5, Vite, bun from the root `mise.toml`, talking to `backend/convex/admin.ts` over Convex live queries and actions). The root `AGENTS.md` rules apply.

## ui-sdk

Before using `ui-sdk`, follow the `ui-sdk` skill if it's installed, and read `node_modules/@ui-sdk/svelte/docs/llms.txt`. To build a new component, also search `node_modules/@ui-sdk/svelte/docs/core.md` by heading, and read `rendering.md` next to it.

## Commands

```sh
bun install
bun run dev      # local Vite dev server
bun run check    # svelte-check + tsc
bun run build    # production build
```
