import { createDialogController } from "@ui-sdk/svelte/dialog";
import type { IconName } from "../components/Icon.svelte";
import type { SectionId } from "./route.svelte";

export type NavItem = { id: SectionId; label: string; icon: IconName; key: string };

export const NAV_GROUPS: Array<{ label: string; items: NavItem[] }> = [
  {
    label: "Operate",
    items: [
      { id: "control", label: "Control Panel", icon: "sliders", key: "1" },
      { id: "releases", label: "Releases", icon: "rocket", key: "2" },
      { id: "packs", label: "Script Packs", icon: "package", key: "3" },
      { id: "analytics", label: "Analytics", icon: "bar-chart", key: "4" },
      { id: "system", label: "System", icon: "activity", key: "5" },
    ],
  },
  {
    label: "People",
    items: [
      { id: "feedback", label: "Feedback", icon: "inbox", key: "6" },
      { id: "accounts", label: "Accounts", icon: "users", key: "7" },
      { id: "invites", label: "Invites & Access", icon: "ticket", key: "8" },
      { id: "community", label: "Community", icon: "grid", key: "9" },
    ],
  },
];

export const NAV_ITEMS = NAV_GROUPS.flatMap((g) => g.items);

/** The command palette's dialog, so triggers in the sidebar and mobile bar can open it. */
export const paletteDialog = createDialogController();
