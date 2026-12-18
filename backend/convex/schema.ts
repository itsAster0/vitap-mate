// Every table. Times are unix seconds. Secrets (access keys, pairing and OAuth
// codes) are stored as SHA-256 hex only.
//
// `regno` lives on `accounts` and linked pack telemetry. Every row a student
// owns links to it by `accountId` with a `by_account` index, so one query per
// table shows a student's whole footprint. A phone is a `devices` row linked
// to the account, a key an `accessKeys` row, a sign-in a `signIns` row.

import { defineSchema, defineTable } from "convex/server";
import { v } from "convex/values";

const nullable = <T extends ReturnType<typeof v.string> | ReturnType<typeof v.number>>(t: T) => v.union(t, v.null());

export const packChannel = v.union(v.literal("stable"), v.literal("preview"), v.literal("dev"));
export const scopeMode = v.union(
  v.literal("paused"), v.literal("cache_only"), v.literal("background_off"),
  v.literal("route_direct"), v.literal("route_proxy"), v.literal("backup_first"),
);
export const packErrorPhase = v.union(
  v.literal("compile"), v.literal("init"), v.literal("view"), v.literal("update"), v.literal("parse"),
  v.literal("diff"), v.literal("theme"), v.literal("lower"), v.literal("budget"), v.literal("oom"),
);
export const packErrorKind = v.union(
  v.literal("lua_error"), v.literal("prop_error"), v.literal("budget_exceeded"), v.literal("oom"),
  v.literal("parse_error"), v.literal("ir_limit"), v.literal("timeout"),
);
export const packErrorInput = v.object({
  entry: v.string(),
  phase: packErrorPhase,
  errorKind: packErrorKind,
  message: v.string(),
  count: v.number(),
  quarantined: v.boolean(),
  at: v.number(),
});
export const packSlot = v.union(v.literal("embedded"), v.literal("slot_a"), v.literal("slot_b"), v.literal("dev_override"));
export const packHealth = v.union(v.literal("confirmed"), v.literal("pending"), v.literal("rolled_back"), v.literal("safe_mode"));

const activePackFields = {
  channel: packChannel,
  version: v.number(),
  sha256: v.string(),
  contentSha256: v.optional(nullable(v.string())),
  slot: packSlot,
  health: packHealth,
};
export const packReport = v.object({
  ...activePackFields,
  api: v.number(),
  engineVersion: v.number(),
  pendingAttempts: v.number(),
  quarantined: v.optional(v.array(v.string())),
  lastRollback: v.optional(v.union(v.object({
    fromVersion: v.number(),
    fromSha256: v.string(),
    reason: v.string(),
    at: v.number(),
  }), v.null())),
});
export const devicePackStatus = v.object({ ...packReport.fields, reportedAt: v.number() });
export const accountActivePack = v.object({ ...activePackFields, deviceId: v.string(), updatedAt: v.number() });
export const accountPackPin = v.object({
  channel: packChannel,
  version: v.number(),
  sha256: v.string(),
  note: v.optional(nullable(v.string())),
  setAt: v.number(),
  setBy: v.string(),
});

export const scriptPack = v.object({
  channel: packChannel,
  contentSha256: v.optional(nullable(v.string())),
  version: v.number(),
  api: v.number(),
  minEngine: v.number(),
  archiveSha256: v.string(),
  archiveBytes: v.number(),
  url: v.string(),
  manifestJson: v.string(),
  signatureB64: v.string(),
  rolloutPct: v.number(),
  autoFrozenAt: v.optional(v.number()),
  autoFreezeReason: v.optional(v.string()),
  pinnedSha256: v.optional(nullable(v.string())),
});

export const settings = v.object({
  alwaysUseVault: v.boolean(),
  phoneWaitSecs: v.number(),
  vaultTtlSecs: nullable(v.number()),
  /** Whether connected apps may cache a VTOP session on the server; omitted on legacy rows (defaults to `sealedVault !== null`). */
  cacheSession: v.optional(v.boolean()),
});

export const loginPhase = v.union(
  /** First engine step is running; an OTP that arrives meanwhile waits in `nextOtp`. */
  v.object({ kind: v.literal("starting"), nextOtp: nullable(v.string()) }),
  /** Waiting for VTOP's OTP mail with the engine's sealed half-done state. */
  v.object({ kind: v.literal("waiting_otp"), sealedState: v.string() }),
  /** Submitting a mailed OTP on the engine; a newer OTP arriving meanwhile waits in `nextOtp`. */
  v.object({ kind: v.literal("checking_otp"), sealedState: v.string(), nextOtp: nullable(v.string()) }),
);

const requestError = v.object({ code: v.string(), message: v.string() });

export const requestPhase = v.union(
  /** Request opened, neither phone nor server started yet. */
  v.object({ kind: v.literal("starting"), phoneError: v.union(requestError, v.null()) }),
  /** Waiting on the phone; `vaultDueAt` is set when the server will take over. */
  v.object({ kind: v.literal("phone"), vaultDueAt: nullable(v.number()), pushSent: v.boolean() }),
  /** Server is signing in with saved credentials; `phoneAsked` is true when the phone was also asked. */
  v.object({ kind: v.literal("server"), phoneAsked: v.boolean(), pushSent: v.boolean(), phoneError: v.union(requestError, v.null()) }),
  v.object({ kind: v.literal("expired") }),
  v.object({ kind: v.literal("success"), cookies: v.string(), source: v.string() }),
  /** A succeeded request whose plaintext cookies were scrubbed after `SCRUB_REQUEST_SECS`. */
  v.object({ kind: v.literal("scrubbed"), source: v.string() }),
  v.object({ kind: v.literal("error"), error: requestError }),
);

/** The key that asked for a session, and from where (the phone's approve sheet). */
export const requestAsker = v.object({
  keyLabel: v.string(),
  via: v.union(v.literal("extension"), v.literal("mcp")),
  /** The address it asked from (an AI app's as our engine saw it on `/mcp`) and whether the key
   * used it before; null when unknown. */
  ip: v.union(v.object({ address: v.string(), seen: v.boolean() }), v.null()),
});

export const feedbackCategory = v.union(v.literal("bug"), v.literal("feature"), v.literal("vtop"), v.literal("other"));
export const communityKind = v.union(v.literal("app"), v.literal("website"), v.literal("tool"));
export const communityProject = v.object({
  id: v.string(),
  name: v.string(),
  maker: v.string(),
  description: v.string(),
  kind: communityKind,
  url: v.string(),
  sourceUrl: v.union(v.string(), v.null()),
  size: v.union(v.literal("wide"), v.literal("card")),
  color: v.union(v.literal("theme"), v.literal("icon")),
  icon: v.union(v.string(), v.null()),
  tint: v.union(v.string(), v.null()),
  until: v.union(v.number(), v.null()),
  hidden: v.boolean(),
  /** Never sent to phones. */
  makerDiscordId: v.string(),
});
export const communityProjectDraft = v.object({
  name: v.optional(v.string()),
  maker: v.optional(v.string()),
  description: v.optional(v.string()),
  kind: v.optional(communityKind),
  url: v.optional(v.string()),
  sourceUrl: v.optional(v.union(v.string(), v.null())),
  sectionId: v.optional(v.string()),
  order: v.optional(v.number()),
  size: v.optional(v.union(v.literal("wide"), v.literal("card"))),
  color: v.optional(v.union(v.literal("theme"), v.literal("icon"))),
  icon: v.optional(v.union(v.string(), v.null())),
  tint: v.optional(v.union(v.string(), v.null())),
  until: v.optional(v.union(v.number(), v.null())),
});
export const communityApplicationFields = v.object({
  name: v.optional(v.string()),
  maker: v.optional(v.string()),
  description: v.optional(v.string()),
  kind: v.optional(communityKind),
  url: v.optional(v.string()),
  sourceUrl: v.optional(v.string()),
});
export const communityApplicationSnapshot = v.object({
  name: v.string(),
  maker: v.string(),
  description: v.string(),
  kind: communityKind,
  url: v.string(),
  sourceUrl: v.union(v.string(), v.null()),
});
/** The page fields shared by the `draft` and `live` rows of `communityPages`.
 * Projects live in `communityProjects`; `sections[].projects` is optional only for legacy rows
 * before migration. */
export const communityPageFields = {
  title: v.string(),
  showOnMore: v.boolean(),
  apply: v.object({ open: v.boolean(), title: v.string(), body: v.string() }),
  topId: v.union(v.string(), v.null()),
  sections: v.array(
    v.object({
      id: v.string(),
      title: v.union(v.string(), v.null()),
      sort: v.optional(v.union(v.literal("manual"), v.literal("popular"), v.literal("upvotes"))),
      sortDir: v.optional(v.union(v.literal("desc"), v.literal("asc"))),
      projects: v.optional(v.array(communityProject)),
    }),
  ),
};

/** `replied`: the developer answered last; a student reply opens it again. */
export const feedbackStatus = v.union(v.literal("open"), v.literal("replied"), v.literal("planned"), v.literal("resolved"));
const feedbackSender = v.union(v.literal("student"), v.literal("dev"));
/** What the app attaches to a report when the student leaves diagnostics on. */
export const feedbackDiagnostics = v.object({
  packVersion: v.optional(v.number()),
  packSha256: v.optional(v.string()),
  packChannel: v.optional(packChannel),
  packHealth: v.optional(packHealth),
  appVersion: v.string(),
  buildCode: v.number(),
  route: v.string(),
  platform: v.string(),
  osVersion: v.string(),
});

export default defineSchema({
  /** One student, by registration number (one row per `regno`). */
  accounts: defineTable({
    packChannel: v.optional(packChannel),
    packPin: v.optional(v.union(accountPackPin, v.null())),
    activePack: v.optional(accountActivePack),
    regno: v.string(),
    settings,
    semesterId: nullable(v.string()),
    sealedVault: nullable(v.string()),
    vaultSavedAt: nullable(v.number()),
    vaultGmail: v.boolean(),
    sealedSession: nullable(v.string()),
    sessionSavedAt: nullable(v.number()),
    sessionSource: nullable(v.string()),
    credentialsRejectedAt: nullable(v.number()),
    /** When the cached session or the saved credentials next expire, so the sweep reads only the
     * rows due; unset when neither is kept. */
    sweepAt: v.optional(v.number()),
    createdAt: v.number(),
    updatedAt: v.number(),
  })
    .index("by_regno", ["regno"])
    .index("by_packChannel", ["packChannel"])
    .index("by_activePackSha", ["activePack.sha256"])
    .index("by_sweepAt", ["sweepAt"]),

  /** An app install, by the id its Ed25519 key gives. With `accountId` it is one of that
   * account's phones (`linkedAt`, `seenAt`); without, it is unlinked or the demo's. */
  devices: defineTable({
    installHash: v.optional(v.string()),
    pack: v.optional(devicePackStatus),
    deviceId: v.string(),
    signKey: v.string(),
    sealKey: v.string(),
    platform: v.string(),
    label: nullable(v.string()),
    /** Unset when there is none, or Google said it is gone (legacy rows may hold `""`). */
    fcmToken: v.optional(v.string()),
    createdAt: v.number(),
    accountId: v.optional(v.id("accounts")),
    linkedAt: v.optional(v.number()),
    seenAt: v.optional(v.number()),
    /** When an inactive demo install is due to be swept; unset on linked accounts. */
    demoExpiresAt: v.optional(v.number()),
  })
    .index("by_deviceId", ["deviceId"])
    .index("by_installHash", ["installHash"])
    .index("by_account", ["accountId"])
    .index("by_packSha", ["pack.sha256"])
    .index("by_packChannelHealth", ["pack.channel", "pack.health"])
    .index("by_demoExpiresAt", ["demoExpiresAt"]),

  /** Account proof tickets: `open` from `auth:proveStart`, `taken` once the verifier starts the proof,
   * then `proved` (with the registration number the proof showed, until `auth:token` uses the
   * ticket up) or `failed`. */
  proofTickets: defineTable({
    ticket: v.string(),
    deviceId: v.string(),
    status: v.union(v.literal("open"), v.literal("taken"), v.literal("proved"), v.literal("failed")),
    expiresAt: v.number(),
    regno: v.optional(v.string()),
    code: v.optional(v.string()),
  })
    .index("by_ticket", ["ticket"])
    .index("by_device", ["deviceId"])
    .index("by_expiresAt", ["expiresAt"]),

  /** Access keys for the extension and MCP clients. */
  accessKeys: defineTable({
    keyHash: v.string(),
    accountId: v.id("accounts"),
    label: v.string(),
    createdAt: v.number(),
    lastUsedAt: nullable(v.number()),
    /** The install that made it: the only phone its session requests go to. */
    deviceId: v.string(),
    outings: v.boolean(),
    /** Whether an AI app may take the student's live VTOP session (`get_session`). Absent is
     * off; our engine's own fetches for its read tools don't need it. */
    session: v.optional(v.boolean()),
    /** Its latest uses, newest first, at most 10. */
    uses: v.array(v.object({ at: v.number(), via: v.union(v.literal("extension"), v.literal("mcp")) })),
    /** Who it is for: the extension (paired with its code) or an AI app. Absent on keys made before
     * it was kept, read from the label then (`keyOf`). */
    kind: v.optional(v.union(v.literal("browser"), v.literal("mcp"))),
    /** The key's latest addresses (the extension's, or the AI app's as our engine saw it on
     * `/mcp`), newest first, at most `MAX_KEY_IPS`: a request from one not listed shows as a new
     * IP on the phone. */
    ips: v.optional(v.array(v.string())),
  })
    .index("by_keyHash", ["keyHash"])
    .index("by_account", ["accountId"]),

  /** The account's latest VTOP sign-ins, at most 10. */
  signIns: defineTable({
    accountId: v.id("accounts"),
    at: v.number(),
    by: v.union(v.literal("server"), v.literal("phone")),
    ok: v.boolean(),
    reason: nullable(v.string()),
  }).index("by_account", ["accountId", "at"]),

  /** Session requests of key holders (lib/accountState.ts `RequestRecord`). Plaintext `cookies`
   * are always scrubbed after `SCRUB_REQUEST_SECS` (30 s), even when `cacheSession` is on
   * (long-lived cached sessions are stored sealed on `accounts.sealedSession`). */
  sessionRequests: defineTable({
    requestId: v.string(),
    accountId: v.id("accounts"),
    /** `"pending"` while in flight (for `by_account_status`), else `"done"`. */
    status: v.union(v.literal("pending"), v.literal("done")),
    phase: requestPhase,
    createdAt: v.number(),
    expiresAt: v.number(),
    phones: v.array(v.string()),
    /** Who asked (lib/accountState.ts `RequestAsker`). */
    asker: v.optional(requestAsker),
  })
    .index("by_requestId", ["requestId"])
    .index("by_account", ["accountId"])
    .index("by_account_status", ["accountId", "status"])
    .index("by_createdAt", ["createdAt"]),

  /** A key made with an extension's pairing code, until it collects it. */
  pairings: defineTable({ codeHash: v.string(), key: v.string(), expiresAt: v.number(), accountId: v.id("accounts") })
    .index("by_codeHash", ["codeHash"])
    .index("by_account", ["accountId"])
    .index("by_expiresAt", ["expiresAt"]),

  oauthClients: defineTable({
    clientId: v.string(),
    name: v.string(),
    redirectUris: v.array(v.string()),
    createdAt: v.number(),
    usedAt: v.number(),
  })
    .index("by_clientId", ["clientId"])
    .index("by_usedAt", ["usedAt"]),

  /** Authorize pages waiting for the app; `accessKey` and `accountId` once approved. */
  oauthRequests: defineTable({
    codeHash: v.string(),
    pollHash: v.string(),
    clientId: v.string(),
    redirectUri: v.string(),
    challenge: v.string(),
    state: nullable(v.string()),
    expiresAt: v.number(),
    accessKey: nullable(v.string()),
    accountId: v.optional(v.id("accounts")),
    /** Set at `expiresAt` so live `pair:info` queries re-run while `keys:store` still reports `pair_expired`. */
    expired: v.optional(v.boolean()),
  })
    .index("by_codeHash", ["codeHash"])
    .index("by_pollHash", ["pollHash"])
    .index("by_account", ["accountId"])
    .index("by_expiresAt", ["expiresAt"]),

  /** One-time codes for `/token`. */
  oauthCodes: defineTable({
    codeHash: v.string(),
    clientId: v.string(),
    redirectUri: v.string(),
    challenge: v.string(),
    accessKey: v.string(),
    expiresAt: v.number(),
    accountId: v.id("accounts"),
  })
    .index("by_codeHash", ["codeHash"])
    .index("by_account", ["accountId"])
    .index("by_expiresAt", ["expiresAt"]),

  /** A forwarding address `otp+<addressId>@`, the student's from the start. Gmail's latest
   * forwarding confirmation is kept readable for a day (until an OTP comes) so a phone that
   * joins during setup can still be shown it. */
  mailboxes: defineTable({
    addressId: v.string(),
    accountId: v.id("accounts"),
    confirmation: nullable(v.string()),
    confirmationAt: nullable(v.number()),
    /** Unix seconds of the latest `gmail_confirm` (`sentAt`), kept past `confirmation`'s 24h TTL
     * so phones joining later know Gmail already confirmed this address. */
    confirmedAt: v.optional(nullable(v.number())),
    lastOtpAt: nullable(v.number()),
    createdAt: v.number(),
    updatedAt: v.number(),
  })
    .index("by_addressId", ["addressId"])
    .index("by_account", ["accountId"])
    .index("by_confirmationAt", ["confirmationAt"]),

  mailboxDevices: defineTable({ addressId: v.string(), deviceId: v.string(), addedAt: v.number(), seenAt: v.number(), accountId: v.id("accounts") })
    .index("by_address", ["addressId"])
    .index("by_device", ["deviceId"])
    .index("by_account", ["accountId"]),

  /** Mail sealed to one install's `sealKey`: the latest OTP and Gmail confirmation. */
  otpInbox: defineTable({
    addressId: v.string(),
    deviceId: v.string(),
    kind: v.union(v.literal("otp"), v.literal("gmail_confirm")),
    sealed: v.string(),
    receivedAt: v.number(),
    expiresAt: v.number(),
    accountId: v.id("accounts"),
  })
    .index("by_address_device_kind", ["addressId", "deviceId", "kind"])
    .index("by_device", ["deviceId"])
    .index("by_account", ["accountId"])
    .index("by_expiresAt", ["expiresAt"]),

  /** Server sign-ins with saved credentials waiting for VTOP's OTP mail (logins.ts). */
  logins: defineTable({
    accountId: v.id("accounts"),
    /** The session request it answers. */
    requestId: v.string(),
    /** Only mail sent from then on (unix seconds) can hold the code. */
    since: v.number(),
    phase: loginPhase,
    expiresAt: v.number(),
  })
    .index("by_account", ["accountId"])
    .index("by_expiresAt", ["expiresAt"]),

  /** Runtime feature flags (managed in the Convex dashboard or via internal mutations). */
  featureFlags: defineTable({
    key: v.string(),
    enabled: v.boolean(),
    message: v.optional(v.string()),
    discordUrl: v.optional(v.string()),
    /** Unix seconds when `enabled` transitioned to true; devices linked earlier keep working. */
    enabledAt: v.optional(v.number()),
    updatedAt: v.number(),
  }).index("by_key", ["key"]),

  /** Students allowed in while the `invite_only` feature flag is enabled (upper-cased regnos). */
  invites: defineTable({
    regno: v.string(),
    note: v.optional(v.string()),
    createdAt: v.number(),
  }).index("by_regno", ["regno"]),

  /** Per-guild channel configuration for the serverless Discord invite bot. */
  discordConfig: defineTable({
    guildId: v.string(),
    requestChannelIds: v.array(v.string()),
    reviewChannelId: v.optional(v.string()),
    /** Auto-accept incoming Discord invite requests while active (optionally bounded by time and/or count). */
    autoAccept: v.optional(
      v.object({
        enabled: v.boolean(),
        /** Unix seconds when auto-accept stops; unset = no time limit. */
        expiresAt: v.optional(v.number()),
        /** Remaining auto-accepts allowed; unset = unlimited. */
        remaining: v.optional(v.number()),
        /** Initial cap when configured (for status display, e.g. `3/10 left`). */
        limit: v.optional(v.number()),
        /** Admin Discord user ID who enabled it. */
        enabledBy: v.optional(v.string()),
        updatedAt: v.number(),
      }),
    ),
    /** Legacy unused Discord Control Panel fields (kept optional for existing prod rows). */
    controlChannelId: v.optional(v.string()),
    controlMessageId: v.optional(v.string()),
    /** Announcement channel for automated release embeds (overrides `DISCORD_UPDATES_CHANNEL_ID`). */
    updatesChannelId: v.optional(v.string()),
    /** Optional opt-in role pinged on release announcements (overrides `DISCORD_UPDATES_ROLE_ID`). */
    updatesRoleId: v.optional(v.string()),
    /** Private channel the student feedback cards go to (overrides `DISCORD_FEEDBACK_CHANNEL_ID`). */
    feedbackChannelId: v.optional(v.string()),
    /** Private channel holding Community application review cards (`/community channel`). */
    communityChannelId: v.optional(v.string()),
    /** Role granted to students when their Community project is approved (overrides `DISCORD_COMMUNITY_ROLE_ID`). */
    communityRoleId: v.optional(v.string()),
    /** Legacy unused Discord Community panel message id (kept optional for existing prod rows). */
    communityMessageId: v.optional(v.string()),
    updatedAt: v.number(),
  }).index("by_guild", ["guildId"]),

  /** Public client config (`config:status`, `GET /v1/config`): one `"default"` row holding the
   * version policy and current script pack (`lib/clientConfig.ts`). */
  clientConfig: defineTable({
    key: v.string(),
    scriptPack: v.optional(scriptPack),
    scriptPacks: v.optional(v.object({
      stable: v.optional(scriptPack),
      preview: v.optional(scriptPack),
      dev: v.optional(scriptPack),
    })),
    versionPolicy: v.object({
      minBuild: nullable(v.number()),
      latestBuild: nullable(v.number()),
      latestVersion: nullable(v.string()),
      allowOfflineRead: v.boolean(),
      playUrl: v.string(),
      sideloadUrl: v.string(),
      noticeId: nullable(v.string()),
      note: nullable(v.string()),
    }),
    updatedAt: v.number(),
  }).index("by_key", ["key"]),

  scriptPackHistory: defineTable({
    ...scriptPack.fields,
    keyId: v.string(),
    status: v.union(v.literal("active"), v.literal("superseded"), v.literal("rolled_back"), v.literal("cleared")),
    notes: v.optional(nullable(v.string())),
    publishedAt: v.number(),
    publishedBy: v.string(),
  })
    .index("by_channel_status", ["channel", "status"])
    .index("by_channel_version", ["channel", "version"])
    .index("by_sha256", ["archiveSha256"])
    .index("by_publishedAt", ["publishedAt"]),

  packInstalls: defineTable({
    installHash: v.string(),
    accountId: v.optional(v.id("accounts")),
    regno: v.optional(nullable(v.string())),
    deviceId: v.optional(nullable(v.string())),
    platform: v.string(),
    pack: devicePackStatus,
    assignedChannel: v.optional(packChannel),
    packPin: v.optional(v.union(accountPackPin, v.null())),
    firstSeenAt: v.number(),
    updatedAt: v.number(),
    /** Only unlinked installs expire, 90 days after their last report. */
    expiresAt: v.optional(v.number()),
  })
    .index("by_installHash", ["installHash"])
    .index("by_account", ["accountId"])
    .index("by_packChannelHealth", ["pack.channel", "pack.health"])
    .index("by_packSha", ["pack.sha256"])
    .index("by_expiresAt", ["expiresAt"]),

  packErrors: defineTable({
    accountId: v.optional(v.id("accounts")),
    regno: v.optional(nullable(v.string())),
    installHash: v.optional(v.string()),
    deviceId: v.string(),
    channel: packChannel,
    version: v.number(),
    sha256: v.string(),
    ...packErrorInput.fields,
    engineVersion: v.number(),
    platform: v.string(),
    expiresAt: v.number(),
  })
    .index("by_at", ["at"])
    .index("by_channel_at", ["channel", "at"])
    .index("by_sha_at", ["sha256", "at"])
    .index("by_installHash", ["installHash"])
    .index("by_account", ["accountId"])
    .index("by_expiresAt", ["expiresAt"]),

  packRollbacks: defineTable({
    installHash: v.optional(v.string()),
    accountId: v.optional(v.id("accounts")),
    regno: v.optional(nullable(v.string())),
    deviceId: v.string(),
    channel: packChannel,
    fromVersion: v.number(),
    fromSha256: v.string(),
    toVersion: v.number(),
    toSha256: v.string(),
    reason: v.string(),
    engineVersion: v.number(),
    platform: v.string(),
    at: v.number(),
    expiresAt: v.number(),
  })
    .index("by_at", ["at"])
    .index("by_channel_at", ["channel", "at"])
    .index("by_installHash", ["installHash"])
    .index("by_account", ["accountId"])
    .index("by_expiresAt", ["expiresAt"]),

  /** Remote kill-switches for VTOP features and parsers (`vtop_login`, `page:attendance`, …).
   * Cleared switches stay as `enabled: false` rows so the config's `updatedAt` keeps moving. */
  killSwitches: defineTable({
    mode: v.optional(scopeMode),
    scope: v.string(),
    enabled: v.boolean(),
    /** Applies only to builds below this one; unset = every build. */
    belowBuild: v.optional(v.number()),
    belowPack: v.optional(v.number()),
    channel: v.optional(packChannel),
    title: v.optional(v.string()),
    message: v.optional(v.string()),
    noticeId: v.optional(v.string()),
    expiresAt: v.optional(v.number()),
    updatedAt: v.number(),
  }).index("by_scope", ["scope"]),

  /** In-app notices; removed ones stay as `active: false`. `revision` bumps on every edit so a
   * dismissed notice shows again once changed. */
  clientNotices: defineTable({
    noticeId: v.string(),
    revision: v.number(),
    active: v.boolean(),
    severity: v.union(v.literal("info"), v.literal("warning"), v.literal("danger")),
    title: v.string(),
    shortMessage: v.string(),
    body: v.string(),
    belowBuild: v.optional(v.number()),
    minBuild: v.optional(v.number()),
    /** Unset = every channel. */
    channels: v.optional(v.array(v.union(v.literal("play"), v.literal("sideload"), v.literal("debug")))),
    dismissible: v.boolean(),
    actionLabel: v.optional(v.string()),
    actionUrl: v.optional(v.string()),
    affectedScopes: v.array(v.string()),
    /** Optional unix seconds when a scheduled notice becomes visible to phones. */
    startsAt: v.optional(v.number()),
    expiresAt: v.optional(v.number()),
    updatedAt: v.number(),
  }).index("by_noticeId", ["noticeId"]),

  /** Tracked app releases waiting for Google Play review to finish, or already announced.
   * Keyed by `versionCode` for idempotent Discord / GitHub / version-policy fan-out. */
  releases: defineTable({
    versionCode: v.number(),
    versionName: v.string(),
    track: v.string(),
    summary: v.string(),
    sections: v.array(v.object({ title: v.string(), items: v.array(v.string()) })),
    status: v.union(v.literal("pending"), v.literal("announced"), v.literal("skipped")),
    /** Last Google Play `releaseLifecycleState` observed by `releases:pollPlay`. */
    playState: v.optional(v.string()),
    /** Last observed Play rollout fraction (0..1), when staged. */
    rolloutFraction: v.optional(v.number()),
    lastCheckedAt: v.optional(v.number()),
    lastError: v.optional(v.string()),
    /** Optional draft GitHub Release to publish (`draft: false`) when live. */
    githubReleaseId: v.optional(v.number()),
    githubReleaseUrl: v.optional(v.string()),
    githubPublishedAt: v.optional(v.number()),
    /** Discord announcement channel & message id (stored for idempotency and rollout edits). */
    discordChannelId: v.optional(v.string()),
    discordMessageId: v.optional(v.string()),
    discordCrossposted: v.optional(v.boolean()),
    announcedAt: v.optional(v.number()),
    announcedBy: v.optional(v.string()),
    createdAt: v.number(),
    updatedAt: v.number(),
  })
    .index("by_versionCode", ["versionCode"])
    .index("by_status_updatedAt", ["status", "updatedAt"]),

  /** Student invite requests submitted via Discord (`/request` or the invite panel modal). */
  inviteRequests: defineTable({
    regno: v.string(),
    guildId: v.string(),
    requestChannelId: v.string(),
    reviewChannelId: v.string(),
    reviewMessageId: v.optional(v.string()),
    discordUserId: v.string(),
    discordUsername: v.string(),
    note: v.optional(v.string()),
    status: v.union(v.literal("pending"), v.literal("approved"), v.literal("denied")),
    decidedBy: v.optional(v.string()),
    decidedAt: v.optional(v.number()),
    createdAt: v.number(),
  })
    .index("by_regno_status", ["regno", "status"])
    .index("by_user_status", ["discordUserId", "status"])
    .index("by_status_createdAt", ["status", "createdAt"]),

  /** The Community projects page, kept twice: `draft` (what the owner arranges) and `live` (what
   * phones read); publishing copies one over the other. `revision` goes up on every change. */
  communityPages: defineTable({
    key: v.union(v.literal("draft"), v.literal("live")),
    revision: v.number(),
    ...communityPageFields,
    /** Draft row only: a code that lets the owner see the draft in the app. */
    preview: v.optional(v.object({ code: v.string(), expiresAt: v.number() })),
    /** Live row only: project ids ranked by popularity (14d*3 + lifetime clicks), updated by
     * `publish` and the 15-min sweep so individual clicks never invalidate `community:page`. */
    clickRanks: v.optional(v.array(v.string())),
    updatedAt: v.number(),
  }).index("by_key", ["key"]),

  /** One row per Community project, flat and directly editable by hand. Top-level fields are live
   * once `published` is true; `draft` holds staged changes waiting for Publish. */
  communityProjects: defineTable({
    projectId: v.string(),
    name: v.string(),
    maker: v.string(),
    description: v.string(),
    kind: communityKind,
    url: v.string(),
    sourceUrl: v.union(v.string(), v.null()),
    sectionId: v.string(),
    order: v.number(),
    size: v.union(v.literal("wide"), v.literal("card")),
    color: v.union(v.literal("theme"), v.literal("icon")),
    icon: v.union(v.string(), v.null()),
    tint: v.union(v.string(), v.null()),
    until: v.union(v.number(), v.null()),
    hidden: v.boolean(),
    /** Never sent to phones. */
    makerDiscordId: v.string(),
    /** False for newly added/approved projects still in draft; true once published. */
    published: v.boolean(),
    /** Optional staged edits waiting for Publish; cleared on Publish. */
    draft: v.optional(communityProjectDraft),
    updatedAt: v.number(),
  })
    .index("by_projectId", ["projectId"])
    .index("by_published", ["published"])
    .index("by_makerDiscordId", ["makerDiscordId"]),

  /** Community project pictures, named by the first 32 hex characters of their SHA-256. The
   * sweep reads rows whose `checkAt` is due, then keeps the ones the page still uses. */
  communityIcons: defineTable({
    hash: v.string(),
    type: v.union(v.literal("image/png"), v.literal("image/jpeg"), v.literal("image/webp")),
    bytes: v.bytes(),
    checkAt: v.number(),
    createdAt: v.number(),
  })
    .index("by_hash", ["hash"])
    .index("by_checkAt", ["checkAt"]),

  /** Active review queue for Discord project requests: pending applications, plus approved ones
   * waiting for Publish. Declined and published applications move to `communityApplicationLogs`. */
  communityApplications: defineTable({
    discordUserId: v.string(),
    discordUsername: v.string(),
    projectId: v.optional(v.string()),
    /** The project an approved new application became. */
    addedProjectId: v.optional(v.string()),
    /** Target project's name at submission time (so icon/link-only edits stay readable). */
    projectName: v.optional(v.string()),
    fields: communityApplicationFields,
    /** Snapshot of the target project before an edit is applied (keeps Discord `Was:` accurate). */
    was: v.optional(communityApplicationSnapshot),
    icon: v.optional(v.string()),
    tint: v.optional(v.string()),
    /** Why the picture sent was not used, in words for the student. */
    iconNote: v.optional(v.string()),
    status: v.union(v.literal("pending"), v.literal("approved"), v.literal("declined")),
    reason: v.optional(v.string()),
    notified: v.optional(v.boolean()),
    decidedAt: v.optional(v.number()),
    /** Its review card. */
    channelId: v.optional(v.string()),
    messageId: v.optional(v.string()),
    createdAt: v.number(),
    updatedAt: v.number(),
  })
    .index("by_user_status", ["discordUserId", "status"])
    .index("by_status_createdAt", ["status", "createdAt"])
    .index("by_status_decidedAt", ["status", "decidedAt"]),

  /** Append-only history of decided/published Community applications, swept after 30 days.
   * Kept separate from `communityProjects` and `communityApplications` so the main tables stay lean. */
  communityApplicationLogs: defineTable({
    /** Original `communityApplications` id string (for Discord card redraws & button checks). */
    applicationId: v.string(),
    action: v.union(v.literal("new"), v.literal("edit")),
    discordUserId: v.string(),
    discordUsername: v.string(),
    projectId: v.optional(v.string()),
    projectName: v.string(),
    fields: communityApplicationFields,
    was: v.optional(communityApplicationSnapshot),
    icon: v.optional(v.string()),
    tint: v.optional(v.string()),
    iconNote: v.optional(v.string()),
    status: v.union(v.literal("approved"), v.literal("declined")),
    reason: v.optional(v.string()),
    notified: v.optional(v.boolean()),
    channelId: v.optional(v.string()),
    messageId: v.optional(v.string()),
    createdAt: v.number(),
    decidedAt: v.number(),
    publishedAt: v.optional(v.number()),
  })
    .index("by_applicationId", ["applicationId"])
    .index("by_user_decidedAt", ["discordUserId", "decidedAt"])
    .index("by_decidedAt", ["decidedAt"])
    .index("by_status_decidedAt", ["status", "decidedAt"]),

  /** One student's upvote on a Community project, keyed by verified account (`regno`). */
  communityUpvotes: defineTable({
    accountId: v.id("accounts"),
    projectId: v.string(),
    createdAt: v.number(),
  })
    .index("by_account", ["accountId"])
    .index("by_project", ["projectId"])
    .index("by_account_project", ["accountId", "projectId"]),

  /** Denormalized upvote counts per Community project (at most MAX_PROJECTS rows) so `community:page`
   * stays cheap and every upvote pushes live counts to subscribed phones. */
  communityVoteCounts: defineTable({
    projectId: v.string(),
    count: v.number(),
  }).index("by_project", ["projectId"]),

  /** Aggregate click totals per Community project served via `/c/<projectId>` (zero PII). */
  communityClickTotals: defineTable({
    projectId: v.string(),
    clicks: v.number(),
    sourceClicks: v.number(),
    lastClickedAt: v.number(),
  }).index("by_project", ["projectId"]),

  /** Daily IST (`YYYY-MM-DD`) click counts per Community project, swept after 90 days. */
  communityClickDaily: defineTable({
    projectId: v.string(),
    day: v.string(),
    clicks: v.number(),
    sourceClicks: v.number(),
  })
    .index("by_project_day", ["projectId", "day"])
    .index("by_day", ["day"]),

  /** A student's feedback conversation with the developer (feedback.ts), mirrored as one card in
   * the private Discord feedback channel. */
  feedbackThreads: defineTable({
    accountId: v.id("accounts"),
    /** `FB` and 4 characters: what the student and the Discord commands call it. Unique. */
    shortId: v.string(),
    category: feedbackCategory,
    title: v.string(),
    status: feedbackStatus,
    diagnostics: v.optional(feedbackDiagnostics),
    /** True when the student attached app logs (relayed to Discord and swept from `feedbackLogs`). */
    hasLogs: v.optional(v.boolean()),
    /** The thread's card, once posted. */
    discordChannelId: v.optional(v.string()),
    discordMessageId: v.optional(v.string()),
    lastMessagePreview: v.string(),
    lastSender: feedbackSender,
    unreadForStudent: v.boolean(),
    messageCount: v.number(),
    createdAt: v.number(),
    updatedAt: v.number(),
  })
    .index("by_account", ["accountId", "updatedAt"])
    .index("by_shortId", ["shortId"])
    .index("by_status_updatedAt", ["status", "updatedAt"]),

  feedbackMessages: defineTable({
    threadId: v.id("feedbackThreads"),
    accountId: v.id("accounts"),
    sender: feedbackSender,
    body: v.string(),
    createdAt: v.number(),
  })
    .index("by_thread", ["threadId", "createdAt"])
    .index("by_account", ["accountId"]),

  /** Temporary app log tail attached to a feedback thread; uploaded to Discord as a file
   * attachment and deleted immediately once delivered (`expiresAt` backstops failed uploads). */
  feedbackLogs: defineTable({
    threadId: v.id("feedbackThreads"),
    accountId: v.id("accounts"),
    content: v.string(),
    createdAt: v.number(),
    expiresAt: v.number(),
  })
    .index("by_thread", ["threadId"])
    .index("by_account", ["accountId"])
    .index("by_expiresAt", ["expiresAt"]),

  /** One-time 60-second codes issued after Discord OAuth for the Admin Dashboard (`POST /admin/auth/exchange`). */
  adminAuthCodes: defineTable({
    codeHash: v.string(),
    discordUserId: v.string(),
    discordUsername: v.string(),
    expiresAt: v.number(),
  })
    .index("by_codeHash", ["codeHash"])
    .index("by_expiresAt", ["expiresAt"]),

  /** Chronological audit trail of admin dashboard actions (swept after 180 days). */
  adminAuditLog: defineTable({
    at: v.number(),
    actor: v.string(),
    actorDiscordId: v.optional(v.string()),
    actorName: v.optional(v.string()),
    source: v.union(v.literal("web"), v.literal("discord"), v.literal("system")),
    action: v.string(),
    target: v.optional(v.string()),
    summary: v.string(),
    details: v.optional(v.string()),
  }).index("by_at", ["at"]),

  /** Cached snapshot of Google Play tracks (`internal`, `friends`, `alpha`, `beta`, `production`). */
  playTrackCache: defineTable({
    key: v.string(),
    fetchedAt: v.number(),
    configured: v.boolean(),
    highestVersionCode: v.union(v.number(), v.null()),
    productionInReview: v.union(
      v.object({ versionCode: v.union(v.number(), v.null()), releaseName: v.union(v.string(), v.null()) }),
      v.null(),
    ),
    tracks: v.array(
      v.object({
        track: v.string(),
        error: v.union(v.string(), v.null()),
        releases: v.array(
          v.object({
            versionCodes: v.array(v.number()),
            releaseName: v.union(v.string(), v.null()),
            state: v.string(),
            rolloutFraction: v.union(v.number(), v.null()),
            status: v.union(v.string(), v.null()),
          }),
        ),
      }),
    ),
  }).index("by_key", ["key"]),
});
