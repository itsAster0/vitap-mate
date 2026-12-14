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

export interface KillSwitch {
  scope: string;
  belowBuild: number | null;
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

export interface AdminOverview {
  config: {
    schema: 1;
    versionPolicy: VersionPolicy;
    killSwitches: KillSwitch[];
    notices: ClientNotice[];
  };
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
    unreadForStudent: boolean;
    createdAt: number;
    updatedAt: number;
  }>;
}

export interface AdminFeedbackThread {
  id: string;
  shortId: string;
  regno: string;
  category: FeedbackCategory;
  title: string;
  status: FeedbackStatus;
  diagnostics: {
    appVersion?: string;
    buildNumber?: number;
    channel?: string;
    androidSdk?: number;
    deviceModel?: string;
    route?: string;
    screen?: string;
  } | null;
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
