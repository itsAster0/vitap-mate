import { createConfirm } from "@ui-sdk/svelte/alert-dialog";

export type ConfirmTone = "accent" | "warn" | "danger" | "ok";

export interface PromptInput {
  label: string;
  value?: string;
  placeholder?: string;
  optional?: boolean;
  maxlength?: number;
  multiline?: boolean;
}

export interface ConfirmRequest {
  title: string;
  body?: string;
  details?: string[];
  /** Shown as a warning banner above the buttons. */
  warning?: string;
  confirmLabel: string;
  cancelLabel?: string;
  tone?: ConfirmTone;
  /** Set by promptText(): the host binds its text field to `answer.value`. */
  input?: PromptInput & { answer: { value: string } };
}

/** One shared alert dialog for every confirm and prompt, rendered by ConfirmHost.svelte. */
export const confirmAction = createConfirm<ConfirmRequest>();

/** Asks for a line (or a few) of text. Resolves the text, or null when cancelled. */
export async function promptText(req: Omit<ConfirmRequest, "input"> & { input: PromptInput }): Promise<string | null> {
  const answer = $state({ value: req.input.value ?? "" });
  const ok = await confirmAction({ ...req, input: { ...req.input, answer } });
  return ok ? answer.value : null;
}
