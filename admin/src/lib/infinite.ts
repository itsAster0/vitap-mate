import type { Attachment } from "svelte/attachments";

export const PAGE_STEP = 80;

/**
 * Calls `onMore` when the sentinel nears the bottom of `root` (or the viewport).
 * The attachment re-runs whenever its arguments change, so a fresh observer fires
 * again after each page lands if the sentinel is still in view.
 */
export function nearEnd(root: HTMLElement | null | undefined, enabled: boolean, onMore: () => void): Attachment<HTMLElement> {
  return (node) => {
    if (!enabled) return;
    const io = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && onMore(), {
      root: root ?? null,
      rootMargin: "240px",
    });
    io.observe(node);
    return () => io.disconnect();
  };
}
