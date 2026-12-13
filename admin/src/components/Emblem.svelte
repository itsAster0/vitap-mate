<script lang="ts">
  let { size = 28 }: { size?: number } = $props();
  const id = `em-${Math.random().toString(36).slice(2, 8)}`;
</script>

<svg width={size} height={size} viewBox="0 0 32 32" aria-hidden="true" focusable="false">
  <defs>
    <linearGradient id="{id}-bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#9d94ff" />
      <stop offset="1" stop-color="#5b4ee6" />
    </linearGradient>
    <linearGradient id="{id}-shine" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#fff" stop-opacity="0.28" />
      <stop offset="0.5" stop-color="#fff" stop-opacity="0" />
    </linearGradient>
  </defs>
  <rect width="32" height="32" rx="8" fill="url(#{id}-bg)" />
  <rect x="0.5" y="0.5" width="31" height="31" rx="7.5" fill="url(#{id}-shine)" stroke="#fff" stroke-opacity="0.18" />
  <path d="M9 10.5l7 12 7-12" fill="none" stroke="#fff" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" />
  <circle cx="16" cy="9.5" r="1.9" fill="#fff" />
</svg>

<style>
  svg {
    display: block;
    flex-shrink: 0;
    filter: drop-shadow(0 4px 12px rgba(110, 98, 245, 0.35));
  }
</style>
