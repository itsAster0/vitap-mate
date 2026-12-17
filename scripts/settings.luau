--!strict
-- Settings: every page's groups and rows, in order. Design: `features/settings`, whose rows
-- `rust/vmate-domain/src/policy/settings_rows/rows.rs` works out today.
--
-- This says where a row goes and what it is called. What a row *is* stays the app's, by its key:
-- * the live part of its text ("Every 12 h", "Gmail · reconnect needed"), and its warnings;
-- * whether this phone and account have it, as Live updates or anything the demo account lacks;
-- * what is asked first: the Insights notes, and everything that deletes;
-- * the permissions and refreshes a switch sets off.
-- The profile header and "Needs attention" stay above the first page, and are not rows.
--
-- A pack can break, so the app must offer Sign out, Clear session, Server and Safe mode without it.
-- Their rows here only give them a place.

-- The pages of `SettingsPage`. `main` is Settings itself; the others open from a row.
type Page =
	"main"
	| "notifications"
	| "appearance"
	| "insights"
	| "calendar_apps"
	| "mess_downloads"
	| "advanced"
	| "developer"
type Row = Setting | UiNode
type Group = { page: Page, title: string?, footer: string?, items: { Row } }

-- Rows -------------------------------------------------------------------------------------------

--- Opens a screen, by its route.
local function open(key: string, icon: Icon, title: string, note: string, route: string, tone: Tone?): Row
	return ui.group_item({
		key = key,
		title = title,
		supporting = note,
		icon = icon,
		tone = tone,
		chevron = true,
		on_press = { name = "open", arg = route },
	})
end

--- Opens another page of this layout. The app sums the page up under its title.
local function page(key: string, icon: Icon, title: string, to: Page): Row
	return ui.group_item({
		key = key,
		title = title,
		icon = icon,
		chevron = true,
		on_press = { name = "page", arg = to },
	})
end

--- A row only the app can run: an Android permission, a system picker, a sign-in, or a setting it
--- reads before the first frame. It answers to the key.
local function native(key: string, icon: Icon, title: string, note: string?, tone: Tone?): Row
	return ui.group_item({
		key = key,
		title = title,
		supporting = note,
		icon = icon,
		tone = tone,
		on_press = { name = "native", arg = key },
	})
end

--- Does something once, by its key.
local function run(key: string, icon: Icon, title: string, note: string, tone: Tone?): Row
	return ui.group_item({
		key = key,
		title = title,
		supporting = note,
		icon = icon,
		tone = tone,
		on_press = { name = "run", arg = key },
	})
end

local function number(
	key: string,
	title: string,
	unit: string,
	default: number,
	min: number,
	max: number,
	note: string
): Row
	return setting.number({
		key = key,
		title = title,
		note = note,
		default = default,
		min = min,
		max = max,
		step = 1,
		unit = unit,
	})
end

-- Pages ------------------------------------------------------------------------------------------

local main: { Group } = {
	{
		page = "main",
		items = {
			open(
				"settings.account",
				"circle-user",
				"Your account",
				"VTOP sign-in, account sync and linked devices",
				"account"
			),
			native("settings.semester", "calendar-range", "Semester"),
			setting.bool({
				key = "semester_picker",
				title = "Show another semester on pages",
				note = "On Exams, Marks, Grades and Calendar",
				icon = "calendar-range",
				default = true,
			}),
			-- Mail forwarding, or a Google sign-in for Gmail.
			native("settings.otp_autofill", "forward", "OTP auto-fill"),
			open(
				"settings.vitian_backup",
				"shield-check",
				"VITian backup",
				"Keeps refreshing without VTOP OTP",
				"vitian_backup"
			),
		},
	},
	{
		page = "main",
		items = {
			page("settings.group.notifications", "bell-ring", "Notifications & updates", "notifications"),
			page("settings.group.appearance", "palette", "Appearance", "appearance"),
			page("settings.group.insights", "sparkles", "Numbers & insights", "insights"),
			page("settings.group.calendar_apps", "calendar-check", "Calendar & apps", "calendar_apps"),
			page("settings.group.mess_downloads", "utensils", "Mess & downloads", "mess_downloads"),
		},
	},
	{
		page = "main",
		items = {
			page("settings.group.advanced", "wrench", "Advanced", "advanced"),
			open(
				"settings.feedback",
				"message-square",
				"Feedback",
				"Report a bug or suggest an idea",
				"feedback"
			),
			open("settings.about", "info", "About", "What's new and credits", "updates"),
		},
	},
	{
		page = "main",
		items = {
			ui.button({
				key = "settings.sign_out",
				label = "Sign out",
				style = "danger",
				icon = "log-out",
				on_press = { name = "native", arg = "settings.sign_out" },
			}),
		},
	},
}

local notifications: { Group } = {
	{
		page = "notifications",
		items = {
			native(
				"sync.toggle",
				"refresh-cw",
				"Check for changes",
				"Check VTOP in the background on your phone and notify you of updates"
			),
		},
	},
	{
		page = "notifications",
		items = {
			native("settings.sync_options", "clock", "How often", "And what to tell you about"),
		},
	},
	{
		page = "notifications",
		items = {
			setting.bool({
				key = "auto_refresh",
				title = "Keep pages up to date",
				note = "When you open a page, and when you come back to the app",
				icon = "refresh-ccw",
				default = false,
			}),
			open(
				"settings.sync_history",
				"history",
				"Sync history",
				"Every check, and what it told you",
				"sync_history"
			),
		},
	},
	{
		page = "notifications",
		title = "On your lock screen",
		footer = "On the lock screen and in the status bar, using data saved on your phone.",
		items = {
			setting.bool({
				key = "live_updates",
				title = "Live updates",
				note = "Shows your current and next class, today's exam papers and pending outing requests.",
				icon = "radio",
				default = false,
			}),
			native("settings.live_updates.kinds", "list-checks", "What to show", "Classes, Exams, Outings"),
			native(
				"settings.live_updates.allow",
				"external-link",
				"Allow Live updates",
				"Allow Live updates in Android settings so they appear on your lock screen and status bar",
				"warning"
			),
		},
	},
	{
		page = "notifications",
		title = "In class",
		footer = "Uses the timetable and exam schedule saved on your phone. "
			.. "Android may switch it on or off a few minutes late.",
		items = {
			native(
				"settings.class_mode",
				"bell-off",
				"Silence during classes and exams",
				"Do Not Disturb is on during each class, and for an exam from reporting time until it ends"
			),
			native(
				"settings.class_mode.allow",
				"external-link",
				"Allow Do Not Disturb access",
				"Allow Vitap Mate so it can silence your phone during classes",
				"warning"
			),
		},
	},
}

-- All but Haptics are read before the first frame, and scripts start after it.
local appearance: { Group } = {
	{
		page = "appearance",
		items = {
			native("settings.design_style.row", "sparkles", "Design style"),
			native(
				"settings.theme_studio",
				"wand-sparkles",
				"Theme Studio",
				"Mix surfaces, glass, pixel & atmospheres"
			),
			native("settings.theme.row", "sun-moon", "Theme"),
			native("settings.pure_black", "moon", "Pure black", "Black backgrounds, for OLED screens"),
			setting.bool({ key = "haptics", title = "Haptics", icon = "vibrate", default = true }),
			native("settings.display_size.row", "zoom-in", "Display size"),
			native("settings.colors", "palette", "Colours"),
			native("settings.icon", "smile", "App icon"),
			native("settings.tabs", "panel-bottom", "Tabs in the bar"),
		},
	},
}

local insights: { Group } = {
	{
		page = "insights",
		title = "Insights",
		items = {
			setting.bool({
				key = "calculated_insights",
				title = "Calculated insights",
				note = "Totals, GPAs, projections, and calculators derived from VTOP",
				icon = "sparkles",
				default = false,
			}),
			-- Only with Calculated insights on.
			setting.bool({
				key = "show_skip_advice",
				title = "Classes you can skip",
				note = "On attendance and the timetable",
				icon = "calendar-minus",
				default = false,
			}),
			native(
				"settings.attendance_guide",
				"book-open",
				"How the numbers work",
				"What each number means and when it can be off"
			),
		},
	},
}

local calendar_apps: { Group } = {
	{
		page = "calendar_apps",
		title = "Calendar",
		footer = 'Adds a "Vitap Mate" calendar on this phone using your saved schedule. '
			.. "Turning this off deletes that calendar.",
		items = {
			native(
				"settings.calendar_sync",
				"calendar-sync",
				"Add to my calendar",
				"Classes for the next two weeks, exams and holidays, in Google Calendar and on your watch"
			),
			native(
				"settings.calendar_sync.allow",
				"external-link",
				"Allow calendar access",
				"Open Permissions, allow Calendar, then come back and turn this on",
				"warning"
			),
		},
	},
	{
		page = "calendar_apps",
		title = "Assistant",
		footer = "Uses only data saved on your phone and can't change anything on VTOP. "
			.. "Works with supported assistants like Gemini.",
		items = {
			setting.bool({
				key = "assistant",
				title = "Answer from my timetable",
				note = "Gemini can ask for your classes, attendance, exams, marks, grades, outings and mess menu",
				icon = "sparkles",
				default = false,
			}),
		},
	},
	{
		page = "calendar_apps",
		items = {
			open(
				"settings.connected_apps",
				"unplug",
				"Connected apps",
				"Browser extension and AI apps",
				"connected_apps"
			),
		},
	},
}

local mess_downloads: { Group } = {
	{
		page = "mess_downloads",
		items = {
			native("settings.mess_timings", "utensils", "Mess timings"),
			ui.native_slot({ key = "settings.download_folder", slot = "download_folder" }),
		},
	},
}

local advanced: { Group } = {
	{
		page = "advanced",
		items = {
			open(
				"settings.connection",
				"network",
				"How the app reaches VTOP",
				"Use Data saver to shrink VTOP pages on slow or limited networks",
				"connection"
			),
			native("settings.server", "server", "Server"),
			open("settings.activity", "history", "Activity", "What the app checked on VTOP", "activity.history"),
			-- Once Developer options are on.
			open(
				"settings.developer",
				"bug",
				"Developer",
				"Sign-in, saved data, refresh times and tools",
				"developer",
				"warning"
			),
		},
	},
}

-- Developer --------------------------------------------------------------------------------------

local developer: { Group } = {
	{
		page = "developer",
		items = { native("dev.enabled", "bug", "Developer options", nil, "warning") },
	},
	{
		page = "developer",
		title = "What happened",
		items = {
			ui.row({ key = "dev.tiles", gap = "xs" }, {
				ui.tile({
					key = "dev.inspector",
					grow = true,
					title = "Inspector",
					text = "Flows with their Kotlin and Rust lines",
					icon = "square-activity",
					primary = true,
					on_press = { name = "open", arg = "inspector" },
				}),
				ui.tile({
					key = "dev.share_logs",
					grow = true,
					title = "Share logs",
					text = "The log file, through the share sheet",
					icon = "share-2",
					on_press = { name = "native", arg = "dev.share_logs" },
				}),
			}),
			run(
				"dev.state_dump",
				"clipboard-list",
				"Write state dump",
				"files/state.json, as the vitapmate.DUMP broadcast"
			),
			setting.bool({
				key = "inspect_traffic",
				title = "Inspect traffic",
				note = "Wi-Fi proxy and user CAs, from the next launch",
				icon = "scan",
				default = false,
			}),
			setting.bool({
				key = "http_engine",
				title = "HttpEngine",
				note = "Android 14+, HTTP/3; from the next launch",
				icon = "zap",
				default = true,
			}),
		},
	},
	{
		page = "developer",
		title = "Session",
		items = {
			native(
				"dev.set_account",
				"key-square",
				"Set credentials without checking",
				"Replace the saved ones; VTOP isn't asked"
			),
			number(
				"dev_session_reuse_min",
				"VTOP sign-in reuse",
				"min",
				0,
				0,
				10080,
				"A saved sign-in older than this signs in again at launch; 0: any age"
			),
			number(
				"dev_vtop_timeout_s",
				"VTOP request timeout",
				"s",
				30,
				5,
				180,
				"One VTOP request, from the next launch"
			),
			number(
				"dev_session_answer_s",
				"Sign-in request timeout",
				"s",
				15,
				3,
				60,
				"How long this phone tries to answer a connected app's sign-in request"
			),
			native("dev.copy_cookies", "cookie", "Copy saved cookies", "Cookie-Editor JSON, for a browser"),
			native(
				"dev.clear_session",
				"unplug",
				"Clear session",
				"Drop VTOP's cookies; the next fetch signs in again",
				"danger"
			),
		},
	},
	{
		page = "developer",
		title = "Refresh",
		footer = "Keep pages up to date and Check for changes are in Settings → Notifications & updates.",
		items = {
			setting.bool({
				key = "show_background_errors",
				title = "Show background errors",
				note = "Toasts when automatic refreshes fail",
				icon = "bell-ring",
				default = false,
			}),
			run(
				"dev.sync_now",
				"refresh-cw",
				"Run background sync now",
				"Once, in the background on this phone, as a scheduled run would"
			),
			run(
				"dev.test_notification",
				"bell-ring",
				"Show a test notification",
				"A sample change, the way background sync posts them"
			),
			run(
				"dev.live_preview",
				"radio",
				"Preview live updates",
				"A sample class on now and an approved outing"
			),
			run(
				"dev.update_preview",
				"download",
				"Preview an update",
				"The update pill (on the tabs) or the level 5 screen, without Play"
			),
			run("dev.community_draft", "sparkles", "Community draft", "See the page before students do"),
		},
	},
	{
		page = "developer",
		title = "Refresh times",
		items = {
			number(
				"dev_page_max_age_h",
				"Page max age",
				"h",
				6,
				1,
				168,
				"Older pages fetch again on open and on return"
			),
			number(
				"dev_just_fetched_min",
				"Just fetched",
				"min",
				10,
				0,
				120,
				"A page that finished this recently while away isn't fetched again"
			),
			number(
				"dev_calendar_max_age_h",
				"Calendar max age",
				"h",
				24,
				1,
				720,
				"The academic calendar fetches again when this old"
			),
			number(
				"dev_sweep_max_age_h",
				"Background refresh age",
				"h",
				12,
				1,
				168,
				"Pages not on screen this old refresh in the open-app sweep"
			),
			number(
				"dev_sweep_cooldown_min",
				"Background refresh gap",
				"min",
				15,
				0,
				1440,
				"At most one sweep in this long"
			),
			number(
				"dev_sweep_quick_s",
				"Quick fetch",
				"s",
				2,
				1,
				60,
				"A sweep starts only after a page fetch this fast"
			),
			number(
				"dev_slow_page_s",
				"Background page timeout",
				"s",
				5,
				1,
				120,
				"A slower page stops the sweep"
			),
			number(
				"dev_fetch_lanes",
				"Pages at once",
				"pages",
				10,
				2,
				40,
				"Page fetches that run at the same time at first; quick fetches add one, a failed or slow one halves it"
			),
			number(
				"dev_fetch_lanes_min",
				"Fewest pages at once",
				"pages",
				2,
				1,
				40,
				"Failed or slow fetches never halve the pages at once below this"
			),
			number(
				"dev_fetch_lanes_max",
				"Most pages at once",
				"pages",
				40,
				1,
				40,
				"Quick fetches never raise the pages at once above this"
			),
			number(
				"dev_slow_fetch_s",
				"Slow link",
				"s",
				4,
				1,
				60,
				"A page fetch this slow halves the pages at once; when recent ones are, the sweep waits"
			),
			number(
				"dev_queue_drop_s",
				"Waiting fetch limit",
				"s",
				60,
				5,
				600,
				"An automatic fetch for a page left behind is dropped after waiting this long"
			),
			number(
				"dev_queue_user_pts",
				"User fetch bonus",
				"pts",
				2000,
				0,
				10000,
				"Priority bonus for runs the student asked for"
			),
			number(
				"dev_queue_shown_pts",
				"On-screen bonus",
				"pts",
				300,
				0,
				2000,
				"Priority bonus while the page is on screen"
			),
			number(
				"dev_queue_screen_pts",
				"Screen fetch priority",
				"pts",
				100,
				0,
				1000,
				"Base priority for fetches started by a screen"
			),
			number(
				"dev_queue_sync_pts",
				"Sync priority",
				"pts",
				60,
				0,
				1000,
				"Base priority for Fetch all and background sync"
			),
			number(
				"dev_queue_sweep_pts",
				"Sweep priority",
				"pts",
				40,
				0,
				1000,
				"Base priority for the open-app stale-page sweep"
			),
			number(
				"dev_queue_history_pts",
				"History sync priority",
				"pts",
				20,
				0,
				1000,
				"Base priority for background class-history refreshes"
			),
			number(
				"dev_queue_waiter_pts",
				"Waiter bonus",
				"pts",
				20,
				0,
				500,
				"Priority bonus per caller currently waiting on a fetch"
			),
			number(
				"dev_queue_age_pts",
				"Queue age bonus",
				"pts/s",
				1,
				0,
				100,
				"Priority gained per second waited so background runs don't starve"
			),
			run("dev.reset_times", "rotate-cw", "Reset times", "Every number on this page back to its default"),
		},
	},
	{
		page = "developer",
		title = "Saved data",
		footer = "Pages fetch again when they open. You stay signed in.",
		items = {
			run(
				"dev.clear_semester",
				"database",
				"Clear this semester's cache",
				"Its pages, class histories and marks seen",
				"danger"
			),
			run(
				"dev.clear_all",
				"trash",
				"Clear all cached pages",
				"Every semester, the profile and grade history",
				"danger"
			),
			run(
				"dev.reset_semester",
				"calendar-range",
				"Reset semester",
				"Ask which semester to show again",
				"danger"
			),
			run(
				"dev.drop_history",
				"calendar-x",
				"Drop latest history entry",
				"Every course, saved until the next refresh"
			),
			run(
				"dev.clear_attendance",
				"circle-minus",
				"Clear attendance",
				"Show it as not posted, until the next refresh"
			),
			run(
				"dev.simulate_changes",
				"flask-conical",
				"Simulate VTOP changes",
				"Roll back one class, one score, one slot and one exam; the next fetch finds them"
			),
		},
	},
	{
		page = "developer",
		title = "Server",
		footer = "Requests are authenticated using a short-lived credential from your verified account, "
			.. "renewed with a key stored only on this phone.",
		items = {
			native("dev.forwarding_server", "server", "Server"),
			number(
				"dev_otp_poll_s",
				"OTP check interval (fallback)",
				"s",
				2,
				1,
				30,
				"How often the OTP prompt checks Gmail, or forwarded mail when the server can't push it"
			),
			native("dev.server_device", "smartphone", "This phone on the server"),
			native(
				"dev.server_device.remove",
				"unplug",
				"Remove this phone from the server",
				"Its keys and push token; it registers again later",
				"danger"
			),
		},
	},
	{
		page = "developer",
		title = "Recovery",
		items = {
			native("dev.safe_mode", "life-buoy", "Safe mode", "Only the scripts that came with the app"),
		},
	},
}

-- `SettingGroups` with each group's page, and nodes beside its settings.
local layout: { Group } = {}
for _, groups in { main, notifications, appearance, insights, calendar_apps, mess_downloads, advanced, developer } do
	for _, group in groups do
		table.insert(layout, group)
	end
end
return layout
