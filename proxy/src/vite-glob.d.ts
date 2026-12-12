// Vitest's `import.meta.glob`; `vite/client` would pull in DOM types that clash with the Worker's.
interface ImportMeta {
  glob(pattern: string, options: { query: "?raw"; import: "default"; eager: true }): Record<string, string>;
}
