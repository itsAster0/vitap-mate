export type NoticeSeverity = "info" | "warning" | "danger";
export type NoticeChannel = "play" | "sideload" | "debug";

export interface VersionPolicy {
  minBuild: number | null;
  latestBuild: number | null;
  latestVersion: string | null;
  allowOfflineRead: boolean;
  playUrl: string;
  sideloadUrl: string;
  noticeId: string | null;
  note: string | null;
}

/** How a kill-switch degrades its scope; `paused` (the default) stops it outright. */
export const SCOPE_MODES = ["paused", "cache_only", "background_off", "route_direct", "route_proxy", "backup_first"] as const;
export type ScopeMode = (typeof SCOPE_MODES)[number];

export interface KillSwitch {
  scope: string;
  /** Absent means `paused`. */
  mode?: ScopeMode;
  belowBuild: number | null;
  /** Pauses only phones whose active script pack is older than this version. */
  belowPack?: number | null;
  /** Limits the switch to phones on one script-pack channel; absent means every channel. */
  channel?: PackChannel | null;
  title: string | null;
  message: string | null;
  noticeId: string | null;
  expiresAt: number | null;
}

export interface ClientNotice {
  id: string;
  revision: number;
  severity: NoticeSeverity;
  title: string;
  shortMessage: string;
  body: string;
  belowBuild: number | null;
  minBuild: number | null;
  channels: NoticeChannel[] | null;
  dismissible: boolean;
  actionLabel: string | null;
  actionUrl: string | null;
  affectedScopes: string[];
  expiresAt: number | null;
  updatedAt: number;
}

/** Every active notice, including ones scheduled to start later (`readAdminNotices`). */
export type AdminClientNotice = ClientNotice & { startsAt: number | null; scheduled: boolean };

export interface AdminOverview {
  config: {
    schema: 1;
    versionPolicy: VersionPolicy;
    killSwitches: KillSwitch[];
    notices: ClientNotice[];
    scriptPack?: ScriptPackConfig | null;
    scriptPacks?: Partial<Record<PackChannel, ScriptPackConfig | null>>;
  };
  allNotices?: AdminClientNotice[];
  flags: {
    inviteOnly: boolean;
    serverInviteOnly: boolean;
    serverFeatures: boolean;
    inviteMessage: string | null;
    discordUrl: string | null;
  };
  knownScopes: {
    global: string[];
    pages: string[];
  };
  counts: {
    accounts: number;
    linkedDevices: number;
    invites: number;
    pendingInvites: number;
    openFeedback: number;
    pendingApps: number;
    pendingReleases: number;
  };
  latestRelease: {
    versionCode: number;
    versionName: string;
    track: string;
    status: "pending" | "announced" | "skipped";
    playState: string;
    rolloutFraction: number | null;
    updatedAt: number;
  } | null;
}

export interface AutoAcceptStatus {
  active: boolean;
  enabled: boolean;
  expired: boolean;
  exhausted: boolean;
  expiresAt: number | null;
  remaining: number | null;
  limit: number | null;
  enabledBy: string | null;
}

export interface AdminInvitesData {
  flags: {
    inviteOnly: boolean;
    serverInviteOnly: boolean;
    serverFeatures: boolean;
    inviteMessage: string | null;
    discordUrl: string | null;
  };
  guildId: string | null;
  autoAccept: AutoAcceptStatus;
  pendingRequests: Array<{
    requestId: string;
    regno: string;
    discordUserId: string;
    discordUsername: string;
    note: string | null;
    createdAt: number;
  }>;
  totalInvites: number;
  matchedInvites?: number;
  hasMore?: boolean;
  invites: Array<{
    regno: string;
    note: string | null;
    createdAt: number;
  }>;
  lookup: {
    regno: string;
    invited: boolean;
    inviteNote: string | null;
    invitedAt: number | null;
    hasAccount: boolean;
    deviceCount: number;
    pendingRequest: {
      requestId: string;
      discordUserId: string;
      discordUsername: string;
      note: string | null;
      createdAt: number;
    } | null;
  } | null;
}

export type CommunityKind = "app" | "website" | "tool";

export interface CommunityProject {
  id: string;
  name: string;
  maker: string;
  description: string;
  kind: CommunityKind;
  url: string;
  sourceUrl: string | null;
  size: "wide" | "card";
  color: "theme" | "icon";
  icon: string | null;
  tint: string | null;
  until: number | null;
  hidden: boolean;
  makerDiscordId: string;
}

export type SectionSort = "manual" | "popular" | "upvotes";
export type SortDir = "desc" | "asc";

export interface CommunitySection {
  id: string;
  title: string | null;
  /** Absent means "manual". */
  sort?: SectionSort;
  /** Absent means "desc". Ignored for "manual". */
  sortDir?: SortDir;
  projects: CommunityProject[];
}

export interface CommunityPage {
  title: string;
  showOnMore: boolean;
  apply: { open: boolean; title: string; body: string };
  topId: string | null;
  sections: CommunitySection[];
}

export interface CommunityApplication {
  id: string;
  discordUserId: string;
  discordUsername: string;
  projectId: string | null;
  addedProjectId: string | null;
  projectName?: string | null;
  fields: {
    name?: string;
    maker?: string;
    description?: string;
    kind?: CommunityKind;
    url?: string;
    sourceUrl?: string;
  };
  icon: string | null;
  tint: string | null;
  iconNote: string | null;
  status: "pending" | "approved" | "declined";
  reason: string | null;
  notified: boolean | null;
  createdAt: number;
  decidedAt: number | null;
}

export interface CommunityClickStats {
  clicks: number;
  sourceClicks: number;
  last7d: number;
  last30d: number;
  lastClickedAt: number | null;
  daily: Array<{ day: string; clicks: number; sourceClicks: number }>;
}

export interface AdminCommunityData {
  draft: CommunityPage;
  draftRevision: number;
  live: CommunityPage;
  liveRevision: number;
  unpublishedChanges: string[];
  voteCounts: Record<string, number>;
  clickStats: Record<string, CommunityClickStats>;
  /** Project ids in live popularity order across all live "popular" sections. */
  liveClickRanks: string[];
  preview: { code: string; expiresAt: number } | null;
  iconBase: string;
  redirectBase: string;
  pendingApplications: CommunityApplication[];
  recentApplications: CommunityApplication[];
}

export type FeedbackStatus = "open" | "replied" | "planned" | "resolved";
export type FeedbackCategory = "bug" | "feature" | "vtop" | "other";

export interface AdminFeedbackList {
  counts: Record<FeedbackStatus, number>;
  threads: Array<{
    id: string;
    shortId: string;
    regno: string;
    category: FeedbackCategory;
    title: string;
    status: FeedbackStatus;
    lastSender: "student" | "dev";
    lastMessagePreview: string;
    messageCount: number;
    hasLogs: boolean;
    diagnostics: FeedbackDiagnostics | null;
    unreadForStudent: boolean;
    createdAt: number;
    updatedAt: number;
  }>;
}

/** Mirrors `feedbackDiagnostics` in backend/convex/schema.ts. */
export interface FeedbackDiagnostics {
  appVersion: string;
  buildCode: number;
  route: string;
  platform: string;
  osVersion: string;
  packVersion?: number;
  packSha256?: string;
  packChannel?: PackChannel;
  packHealth?: PackHealth;
}

// ---- Discord wiring & deployed guides -----------------------------------------------------------

export interface AdminDiscordConfig {
  botConfigured: boolean;
  guildId: string | null;
  envGuildId: string | null;
  requestChannelIds: string[];
  reviewChannelId: string | null;
  updatesChannelId: string | null;
  updatesRoleId: string | null;
  feedbackChannelId: string | null;
  communityChannelId: string | null;
  communityRoleId: string | null;
  envFallbacks: {
    updatesChannelId: string | null;
    updatesRoleId: string | null;
    feedbackChannelId: string | null;
    communityRoleId: string | null;
  };
  updatedAt: number | null;
}

export type BackfillCommunityRolesResult =
  | {
      ok: true;
      guildId: string;
      roleId: string;
      total: number;
      assigned: number;
      failed: Array<{ discordUserId: string; error: string }>;
    }
  | { ok: false; error: string };

export type DiscordPanelKind = "invite" | "community";

export interface PostDiscordPanelResult {
  ok: boolean;
  messageId?: string;
  error?: string;
}

/** An item in `guides/updates.json` is either plain text or a rich `{ text }` entry. */
export type GuideItem = string | { text: string; [key: string]: unknown };

export interface GuideRelease {
  version: string;
  code: number;
  summary?: string;
  sections?: Array<{ title: string; items: GuideItem[] }>;
}

export interface GuideForwardingBlock {
  type: string;
  step?: number;
  title?: string;
  body?: string;
  text?: string;
  tone?: string;
  image?: string;
  caption?: string;
  callout?: { text: string; tone?: string };
}

export interface AdminGuidesData {
  updates: {
    schema?: number;
    features?: Array<{ title: string; items: GuideItem[] }>;
    releases?: GuideRelease[];
  };
  forwarding: {
    schema?: number;
    title?: string;
    subtitle?: string;
    blocks?: GuideForwardingBlock[];
  };
}

export interface AdminFeedbackThread {
  id: string;
  shortId: string;
  regno: string;
  category: FeedbackCategory;
  title: string;
  status: FeedbackStatus;
  diagnostics: FeedbackDiagnostics | null;
  hasLogs: boolean;
  unreadForStudent: boolean;
  createdAt: number;
  updatedAt: number;
  messages: Array<{
    id: string;
    sender: "student" | "dev";
    body: string;
    createdAt: number;
  }>;
  logs: { content: string; expiresAt: number } | null;
}

export interface AdminRelease {
  versionCode: number;
  versionName: string;
  track: string;
  status: "pending" | "announced" | "skipped";
  playState: string;
  rolloutFraction: number | null;
  summary: string;
  sections: Array<{ title: string; items: string[] }>;
  githubReleaseUrl: string | null;
  githubPublishedAt: number | null;
  discordMessageId: string | null;
  announcedAt: number | null;
  announcedBy: string | null;
  lastCheckedAt: number | null;
  lastError: string | null;
  createdAt: number;
  updatedAt: number;
}

// ---- Play track matrix & CI ------------------------------------------------------------------

export const PLAY_TRACKS = ["internal", "friends", "alpha", "beta", "production"] as const;
export type PlayTrackName = (typeof PLAY_TRACKS)[number];

export interface PlayTrackRelease {
  versionCodes: number[];
  releaseName: string | null;
  state: string;
  rolloutFraction: number | null;
  status: string | null;
}

export interface PlayTrackSnapshot {
  track: string;
  error: string | null;
  releases: PlayTrackRelease[];
}

export interface PlayInReview {
  versionCode: number | null;
  releaseName: string | null;
}

export interface AdminPlayTracks {
  playConfigured: boolean;
  githubConfigured: boolean;
  updatesGuideCodes: number[];
  snapshot: {
    fetchedAt: number;
    configured: boolean;
    highestVersionCode: number | null;
    productionInReview: PlayInReview | null;
    tracks: PlayTrackSnapshot[];
  } | null;
}

export type RefreshPlayTracksResult =
  | { ok: true; configured: false }
  | {
      ok: true;
      configured: true;
      tracks: PlayTrackSnapshot[];
      highestVersionCode: number | null;
      productionInReview: PlayInReview | null;
    }
  | { ok: false; error: string };

export type PlayPromoteAction = "testing" | "production" | "widen";

export type PlayPromoteResult =
  | { ok: true; tracks: string[]; rollout: number; message: string }
  | { ok: false; inReview?: boolean; message: string };

export type PlayRolloutResult =
  | { ok: true; status: "halted" | "inProgress"; rollout: number; message: string }
  | { ok: false; inReview?: boolean; message: string };

export interface CiWorkflowRun {
  id: number;
  workflow: string;
  name: string;
  status: string;
  conclusion: string | null;
  event: string;
  headBranch: string;
  headSha: string;
  commitTitle: string | null;
  htmlUrl: string;
  createdAt: string;
  updatedAt: string;
}

export type AdminCiStatus =
  | { ok: true; configured: false }
  | {
      ok: true;
      configured: true;
      repo: string;
      mainVersion: { versionName: string; versionCode: number } | null;
      runs: CiWorkflowRun[];
      warnings: string[];
    }
  | { ok: false; error: string };

export type CiTrack = "internal" | "testing" | "production";

export interface CiTriggerArgs {
  ref?: string;
  upload: boolean;
  track: CiTrack;
  rollout?: string;
  testBuild?: boolean;
  testerNote?: string;
}

export type CiTriggerResult =
  | { ok: true; configured: false }
  | { ok: true; configured: true; workflow: string; ref: string }
  | { ok: false; status?: number; error: string };

// ---- Accounts --------------------------------------------------------------------------------

export const ACCOUNT_FILTERS = ["all", "active7d", "vault", "mailbox", "keys", "rejected"] as const;
export type AccountFilter = (typeof ACCOUNT_FILTERS)[number];

export interface AdminAccountRow {
  regno: string;
  createdAt: number;
  updatedAt: number;
  semesterId: string | null;
  deviceCount: number;
  fcmCount: number;
  keyCount: number;
  browserKeys: number;
  mcpKeys: number;
  hasVault: boolean;
  hasSession: boolean;
  cacheSession: boolean;
  hasMailbox: boolean;
  mailboxConfirmed: boolean;
  lastOtpAt: number | null;
  credentialsRejectedAt: number | null;
  latestSeenAt: number | null;
  openFeedbackCount: number;
  invited: boolean;
  active7d: boolean;
  packChannel?: PackChannel;
  packPin?: AccountPackPin | null;
  activePack?: AccountActivePack | null;
}

/** Narrows the accounts list by script-pack channel, pin or fleet health. */
export const ACCOUNT_PACK_FILTERS = ["all", "stable", "preview", "dev", "pinned", "unhealthy"] as const;
export type AccountPackFilter = (typeof ACCOUNT_PACK_FILTERS)[number];

export interface AdminAccountsList {
  summary: Record<AccountFilter, number>;
  matched: number;
  hasMore?: boolean;
  accounts: AdminAccountRow[];
}

export interface AdminAccountDetail {
  regno: string;
  createdAt: number;
  updatedAt: number;
  semesterId: string | null;
  settings: {
    alwaysUseVault: boolean;
    phoneWaitSecs: number;
    vaultTtlSecs: number | null;
    cacheSession: boolean;
  };
  hasVault: boolean;
  vaultSavedAt: number | null;
  vaultGmail: boolean;
  hasSession: boolean;
  sessionSavedAt: number | null;
  sessionSource: string | null;
  credentialsRejectedAt: number | null;
  invite: { note: string | null; createdAt: number } | null;
  packChannel?: PackChannel;
  packPin?: AccountPackPin | null;
  activePack?: AccountActivePack | null;
  devices: Array<{
    deviceId: string;
    platform: string;
    label: string | null;
    createdAt: number;
    linkedAt: number | null;
    seenAt: number | null;
    hasFcmToken: boolean;
    installHash?: string | null;
    pack?: DevicePackStatus | null;
  }>;
  keys: Array<{
    id: string;
    label: string;
    kind: "browser" | "mcp";
    deviceId: string;
    createdAt: number;
    lastUsedAt: number | null;
    outings: boolean;
    session: boolean;
    ipCount: number;
    recentUses: Array<{ at: number; via: "extension" | "mcp" }>;
  }>;
  mailbox: {
    /** `confirmedAt` or `lastOtpAt` set; covers mailboxes made before `confirmedAt` was tracked. */
    confirmed: boolean;
    confirmedAt: number | null;
    lastOtpAt: number | null;
    hasPendingConfirmation: boolean;
    confirmationAt: number | null;
    subscriberCount: number;
    createdAt: number;
  } | null;
  signIns: Array<{
    at: number;
    by: "server" | "phone";
    ok: boolean;
    reason: string | null;
  }>;
  feedbackThreads: Array<{
    shortId: string;
    category: FeedbackCategory;
    title: string;
    status: FeedbackStatus;
    messageCount: number;
    updatedAt: number;
  }>;
}

export interface AccountActionResult {
  ok: boolean;
  regno: string;
}

export interface AccountSendPushResult {
  ok: boolean;
  outcome: string;
  sent: number;
  total: number;
  results: Array<{ deviceId: string; label: string | null; outcome: string }>;
}

// ---- System health, probes, audit --------------------------------------------------------------

export interface AdminSystemHealth {
  env: {
    engine: boolean;
    verifier: boolean;
    proxy: boolean;
    proxyUrl: string | null;
    firebase: boolean;
    play: boolean;
    github: boolean;
    discordBot: boolean;
    discordGuild: boolean;
  };
  queues: {
    sessionRequests: {
      pending: number;
      success: number;
      error: number;
      expired: number;
      viaExtension: number;
      viaMcp: number;
      recentErrors: Array<{ requestId: string; code: string; message: string; at: number; via: string | null }>;
    };
    activeLogins: { total: number; starting: number; waitingOtp: number; checkingOtp: number };
    proofTickets: { open: number; taken: number; proved: number; failed: number; failureCodes: Record<string, number> };
    signIns24h: {
      total: number;
      ok: number;
      failed: number;
      serverTotal: number;
      serverFailed: number;
      phoneTotal: number;
      phoneFailed: number;
      topReasons: Array<{ reason: string; count: number }>;
    };
    pairings: number;
    oauthRequests: number;
    otpInbox: number;
    unlinkedDevices: number;
    demoDevices: number;
  };
  oauthClients: Array<{
    clientId: string;
    name: string;
    redirectCount: number;
    createdAt: number;
    usedAt: number;
  }>;
  counts: {
    accounts: number;
    devices: number;
    accessKeys: number;
    mailboxes: number;
    feedbackThreads: number;
    releases: number;
    invites: number;
    auditLog: number;
  };
}

export interface AdminProbeService {
  id: string;
  label: string;
  configured: boolean;
  ok: boolean;
  status: number | null;
  latencyMs: number | null;
  error: string | null;
}

export interface AdminProbeResult {
  probedAt: number;
  services: AdminProbeService[];
}

export type SweepKind = "fiveMinutes" | "quarter";

export interface AdminAuditEntry {
  id: string;
  at: number;
  actor: string;
  actorName: string | null;
  source: "web" | "discord";
  action: string;
  target: string | null;
  summary: string;
  details: string | null;
}

// ---- Analytics -------------------------------------------------------------------------------

export type AnalyticsWindow = 30 | 90;

export interface AdminAnalytics {
  windowDays: AnalyticsWindow;
  summary: {
    totalAccounts: number;
    newAccounts7d: number;
    newAccounts30d: number;
    linkedDevices: number;
    activeLinked7d: number;
    activeLinked30d: number;
    activeAccounts7d: number;
    activeAccounts30d: number;
    unlinkedDevices: number;
    demoDevices: number;
    fcmDevices: number;
    fcmRate: number;
  };
  adoption: {
    totalAccounts: number;
    mailboxSetup: number;
    mailboxConfirmed: number;
    hasVault: number;
    cacheSession: number;
    hasExtensionKey: number;
    hasMcpKey: number;
    totalKeys: number;
    activeKeys30d: number;
  };
  dailySignups: Array<{ day: string; count: number }>;
  communityClicks: {
    totalClicks: number;
    totalSourceClicks: number;
    last7d: number;
    last30d: number;
    daily: Array<{ day: string; clicks: number; sourceClicks: number }>;
  };
  feedbackByCategory: Record<FeedbackCategory, number>;
  feedbackByBuild: Array<{
    buildCode: number | null;
    appVersion: string | null;
    open: number;
    total: number;
    bugs: number;
  }>;
}

// ---- Script packs ----------------------------------------------------------------------------

export const PACK_CHANNELS = ["dev", "preview", "stable"] as const;
export type PackChannel = (typeof PACK_CHANNELS)[number];
export type PackSlot = "embedded" | "slot_a" | "slot_b" | "dev_override";
export type PackHealth = "confirmed" | "pending" | "rolled_back" | "safe_mode";

export interface ScriptPackConfig {
  channel: PackChannel;
  version: number;
  api: number;
  minEngine: number;
  archiveSha256: string;
  contentSha256?: string | null;
  archiveBytes: number;
  url: string;
  manifestJson: string;
  signatureB64: string;
  /** 0–100. */
  rolloutPct: number;
  pinnedSha256?: string | null;
  /** Set when the server froze this pack's rollout to 0% on a crash spike. */
  autoFrozenAt?: number | null;
  autoFreezeReason?: string | null;
}

export interface DevicePackStatus {
  channel: PackChannel;
  version: number;
  api: number;
  engineVersion: number;
  sha256: string;
  contentSha256?: string | null;
  slot: PackSlot;
  health: PackHealth;
  pendingAttempts: number;
  lastRollback?: { fromVersion: number; fromSha256: string; reason: string; at: number } | null;
  /** Entry paths (like `screens/biometric.luau`) that crashed and now fall back to the baseline. */
  quarantined?: string[];
  reportedAt: number;
}

export interface AccountPackPin {
  channel: PackChannel;
  version: number;
  sha256: string;
  note?: string | null;
  setAt: number;
  setBy: string;
}

export interface AccountActivePack {
  channel: PackChannel;
  version: number;
  sha256: string;
  contentSha256?: string | null;
  slot: PackSlot;
  health: PackHealth;
  deviceId: string;
  updatedAt: number;
}

export interface ScriptPackChannelStats {
  active: ScriptPackConfig | null;
  cohortCount: number;
  deviceCount: number;
  confirmedCount: number;
  pendingCount: number;
  rolledBackCount: number;
  safeModeCount: number;
  rollbacks24h: number;
  bySha: Array<{ sha256: string; version: number; count: number; confirmed: number; unhealthy: number }>;
}

export interface ScriptPackAlert {
  channel: PackChannel;
  version: number;
  sha256: string;
  rollbacks: number;
  devices: number;
  ratePct: number;
  topReason: string;
}

export interface AdminScriptPacksOverview {
  channels: Record<PackChannel, ScriptPackChannelStats>;
  totalReportedDevices: number;
  anonymousReportedDevices?: number;
  totalUnhealthyDevices: number;
  alerts: ScriptPackAlert[];
  totalErrors24h?: number;
  quarantinedDevices?: number;
  autoFrozen?: ScriptPackAutoFrozen[];
  errorAlerts?: ScriptPackErrorAlert[];
}

export interface ScriptPackAutoFrozen {
  channel: PackChannel;
  version: number;
  sha256: string;
  reason: string;
  frozenAt: number;
}

export interface ScriptPackErrorAlert {
  kind: "vtop_parse_spike" | "script_crash_spike";
  channel: PackChannel;
  entry: string;
  sha256: string;
  version: number;
  uniqueInstalls: number;
  totalHits: number;
  topMessage: string;
  lastAt: number;
}

export const PACK_ERROR_PHASES = ["compile", "init", "view", "update", "parse", "diff", "theme", "lower", "budget", "oom"] as const;
export type PackErrorPhase = (typeof PACK_ERROR_PHASES)[number];
export type PackErrorKind = "lua_error" | "prop_error" | "budget_exceeded" | "oom" | "parse_error" | "ir_limit" | "timeout";

/** `admin:scriptPackErrors`. */
export interface AdminScriptPackErrors {
  groups: Array<{
    channel: PackChannel;
    version: number;
    sha256: string;
    entry: string;
    phase: PackErrorPhase;
    errorKind: PackErrorKind;
    message: string;
    uniqueInstalls: number;
    totalHits: number;
    quarantinedCount: number;
    lastAt: number;
  }>;
  events: Array<{
    id: string;
    regno: string | null;
    installHash: string | null;
    deviceId: string;
    channel: PackChannel;
    version: number;
    sha256: string;
    entry: string;
    phase: PackErrorPhase;
    errorKind: PackErrorKind;
    message: string;
    count: number;
    quarantined: boolean;
    engineVersion: number;
    platform: string;
    at: number;
  }>;
}

export type ScriptPackHistoryStatus = "active" | "superseded" | "rolled_back" | "cleared";

export interface ScriptPackHistoryItem {
  id: string;
  channel: PackChannel;
  version: number;
  api: number;
  minEngine: number;
  archiveSha256: string;
  contentSha256: string | null;
  archiveBytes: number;
  url: string;
  manifestJson: string;
  signatureB64: string;
  keyId: string;
  rolloutPct: number;
  pinnedSha256: string | null;
  status: ScriptPackHistoryStatus;
  notes: string | null;
  publishedAt: number;
  publishedBy: string;
}

export interface AdminScriptPackHistory {
  items: ScriptPackHistoryItem[];
}

export interface AdminScriptPackRollbacks {
  groups: Array<{ channel: PackChannel; fromVersion: number; fromSha256: string; reason: string; count: number; lastAt: number }>;
  events: Array<{
    id: string;
    regno: string | null;
    installHash?: string | null;
    deviceId: string;
    channel: PackChannel;
    fromVersion: number;
    fromSha256: string;
    toVersion: number;
    toSha256: string;
    reason: string;
    engineVersion: number;
    platform: string;
    at: number;
  }>;
}

export type CohortFilter = PackChannel | "pinned";

export interface AdminScriptPackCohorts {
  items: Array<{
    regno: string;
    packChannel: PackChannel;
    packPin: AccountPackPin | null;
    activePack: AccountActivePack | null;
    deviceCount: number;
  }>;
}

/** Arguments of `admin:publishScriptPack`. */
export interface PublishScriptPackArgs {
  channel: PackChannel;
  version: number;
  api: number;
  minEngine: number;
  archiveSha256: string;
  contentSha256?: string;
  archiveBytes: number;
  url: string;
  manifestJson: string;
  signatureB64: string;
  rolloutPct: number;
  pinnedSha256?: string;
  notes?: string;
}

/** Result of `admin:presignScriptPackUpload`: a one-shot PUT URL into the Railway Bucket, if the server has one. */
export type PresignScriptPackUploadResult =
  | { configured: false }
  | {
      configured: true;
      uploadUrl: string;
      publicUrl: string;
      objectKey: string;
      expiresAt: number;
      /** Send these exactly: they include `Content-Type: application/gzip` and `Cache-Control: public, max-age=60`. */
      headers: Record<string, string>;
    };
