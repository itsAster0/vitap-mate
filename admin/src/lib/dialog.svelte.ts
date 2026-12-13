/** In-app replacements for window.confirm() / window.prompt(), rendered by ConfirmDialog.svelte. */

export type DialogTone = "accent" | "danger" | "warn" | "ok";

export interface DialogRequest {
  title: string;
  body?: string;
  /** Optional bullet list shown under the body (e.g. the changes about to publish). */
  details?: string[];
  confirmLabel?: string;
  cancelLabel?: string;
  tone?: DialogTone;
  input?: {
    label: string;
    value?: string;
    placeholder?: string;
    optional?: boolean;
    maxlength?: number;
    multiline?: boolean;
  };
}

interface OpenDialog extends DialogRequest {
  id: number;
  resolve: (value: string | null) => void;
}

class DialogStore {
  current = $state<OpenDialog | null>(null);
  private nextId = 1;

  private open(req: DialogRequest): Promise<string | null> {
    // A newer dialog cancels an older one rather than stacking them.
    this.current?.resolve(null);
    return new Promise((resolve) => {
      this.current = { ...req, id: this.nextId++, resolve };
    });
  }

  /** Resolves true when the user confirms. */
  async confirm(req: Omit<DialogRequest, "input">): Promise<boolean> {
    return (await this.open(req)) !== null;
  }

  /** Resolves the entered text, or null when cancelled. */
  prompt(req: DialogRequest & { input: NonNullable<DialogRequest["input"]> }): Promise<string | null> {
    return this.open(req);
  }

  settle(value: string | null) {
    const cur = this.current;
    if (!cur) return;
    this.current = null;
    cur.resolve(value);
  }
}

export const dialog = new DialogStore();
