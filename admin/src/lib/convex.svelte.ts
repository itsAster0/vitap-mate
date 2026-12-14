import { createToaster } from "@ui-sdk/svelte/toast";
import { anyApi } from "convex/server";
import { auth } from "./auth.svelte";
import { errorMessage } from "./format";

export const toaster = createToaster({ duration: 4500 });

export const toasts = {
  ok: (text: string) => toaster.success(text),
  err: (text: string) => toaster.error(text),
};

/** Reactive Convex live query subscription backed by Svelte 5 runes. */
export function useQuery<T>(fnName: string, argsFn: () => Record<string, unknown> | null = () => ({})) {
  let data = $state<T | undefined>(undefined);
  let error = $state<string | null>(null);
  let loading = $state(true);

  $effect(() => {
    const client = auth.client;
    const args = argsFn();
    if (!client || args === null) {
      data = undefined;
      loading = false;
      return;
    }
    loading = true;
    error = null;
    const ref = anyApi.admin[fnName];
    const unsub = client.onUpdate(
      ref,
      args,
      (value: unknown) => {
        data = value as T;
        error = null;
        loading = false;
      },
      (err: Error) => {
        const msg = errorMessage(err);
        error = msg;
        loading = false;
        if (msg.toLowerCase().includes("sign-in") || msg.toLowerCase().includes("unauthenticated")) {
          auth.logout("Admin session expired. Sign in again.");
        }
      },
    );
    return () => {
      unsub();
    };
  });

  return {
    get data() {
      return data;
    },
    get error() {
      return error;
    },
    get loading() {
      return loading;
    },
  };
}

/** Calls an `admin:<fnName>` action with automatic toast error handling. */
export async function callAdmin<T = unknown>(fnName: string, args: Record<string, unknown>, successToast?: string): Promise<T | null> {
  const client = auth.client;
  if (!client) {
    toasts.err("Not signed in.");
    return null;
  }
  try {
    const result = (await client.action(anyApi.admin[fnName], args)) as T;
    if (successToast) toasts.ok(successToast);
    return result;
  } catch (err) {
    const msg = errorMessage(err);
    if (msg.toLowerCase().includes("sign-in") || msg.toLowerCase().includes("unauthenticated")) {
      auth.logout("Admin session expired. Sign in again.");
    } else {
      toasts.err(msg);
    }
    return null;
  }
}
