import { ConvexClient } from "convex/browser";

const DEFAULT_SERVER = (import.meta.env.VITE_CONVEX_URL as string | undefined)?.trim() || "https://vmate.aster0.dev";
const STORAGE_SESSION = "vmate_admin_session_v1";
const STORAGE_SERVER = "vmate_admin_server_v1";

export interface AdminSession {
  jwt: string;
  expiresAt: number; // unix ms
  user: { id: string; username: string };
}

function loadServerUrl(): string {
  const saved = localStorage.getItem(STORAGE_SERVER)?.trim();
  return saved || DEFAULT_SERVER;
}

function loadSession(): AdminSession | null {
  try {
    const raw = localStorage.getItem(STORAGE_SESSION);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as AdminSession;
    if (!parsed?.jwt || typeof parsed.expiresAt !== "number" || parsed.expiresAt <= Date.now() + 30_000) {
      localStorage.removeItem(STORAGE_SESSION);
      return null;
    }
    return parsed;
  } catch {
    localStorage.removeItem(STORAGE_SESSION);
    return null;
  }
}

class AuthState {
  serverUrl = $state(loadServerUrl());
  session = $state<AdminSession | null>(loadSession());
  exchanging = $state(false);
  authError = $state<string | null>(null);
  client = $state<ConvexClient | null>(null);

  constructor() {
    if (this.session) {
      this.connectClient();
    }
    void this.handleCallbackFromUrl();
  }

  private connectClient() {
    if (this.client) {
      void this.client.close();
      this.client = null;
    }
    const jwt = this.session?.jwt;
    if (!jwt) return;
    const c = new ConvexClient(this.serverUrl);
    c.setAuth(async () => this.session?.jwt ?? null);
    this.client = c;
  }

  setServerUrl(url: string) {
    const cleaned = url.trim().replace(/\/+$/, "");
    if (!cleaned) return;
    this.serverUrl = cleaned;
    localStorage.setItem(STORAGE_SERVER, cleaned);
  }

  startLogin() {
    this.authError = null;
    const target = `${this.serverUrl.replace(/\/+$/, "")}/admin/auth/login?origin=${encodeURIComponent(window.location.origin)}`;
    window.location.href = target;
  }

  logout(message?: string) {
    this.session = null;
    localStorage.removeItem(STORAGE_SESSION);
    if (this.client) {
      void this.client.close();
      this.client = null;
    }
    if (message) this.authError = message;
  }

  private async handleCallbackFromUrl() {
    const url = new URL(window.location.href);
    const code = url.searchParams.get("code");
    const err = url.searchParams.get("auth_error");
    if (!code && !err) return;

    // Strip query params immediately so the one-time code doesn't stay in browser history.
    url.searchParams.delete("code");
    url.searchParams.delete("auth_error");
    window.history.replaceState({}, "", url.pathname + url.search + url.hash);

    if (err) {
      this.authError =
        err === "forbidden"
          ? "That Discord account is not authorized as admin."
          : err === "access_denied"
            ? "Discord sign-in was cancelled."
            : `Discord sign-in failed (${err}).`;
      return;
    }

    if (!code) return;
    this.exchanging = true;
    this.authError = null;
    try {
      const res = await fetch(`${this.serverUrl.replace(/\/+$/, "")}/admin/auth/exchange`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ code }),
      });
      const body = (await res.json().catch(() => null)) as (AdminSession & { error?: string }) | null;
      if (!res.ok || !body?.jwt) {
        this.authError = body?.error || `Sign-in failed (HTTP ${res.status}).`;
        return;
      }
      this.session = { jwt: body.jwt, expiresAt: body.expiresAt, user: body.user };
      localStorage.setItem(STORAGE_SESSION, JSON.stringify(this.session));
      this.connectClient();
    } catch (e) {
      this.authError = e instanceof Error ? e.message : "Could not reach backend to complete sign-in.";
    } finally {
      this.exchanging = false;
    }
  }
}

export const auth = new AuthState();
