--!strict
-- The vitapmate script engine, `api = 0`. Internal until real screens have proved every primitive;
-- only then does it freeze as `api = 1`.
--
-- Every script runs in a sandbox: no files, sockets, `require`, `os`, `debug` or `print`. A pack's
-- `pack.toml` lists its entry points and capabilities; what it does not ask for is nil here.
--
-- UI is semantic. There is no dp, no hex colour and no offset: ask for a `Tone`, a `Gap` or a
-- `TextStyle`, and the student's theme decides the rest. Nothing calls a script per frame: motion is
-- described once and runs natively.
--
-- The names match `rust/vmate-domain/src/ui_ir.rs`. A `ui.*` or `draw.*` call refuses a misspelt or
-- mistyped prop at once, naming your file and line; the type checker lets an extra one through.
--
-- Check scripts with Luau's new type solver: the old one takes `tone = "accent"` for any string.

-- Host libraries ---------------------------------------------------------------------------------

export type HtmlAttrs = { [string]: string }

--- One matched element. `inner` is its inner HTML, for another `html` call.
export type HtmlElement = { attrs: HtmlAttrs, inner: string }

--- One table row. `cells` are inner HTML; `is_th_only` marks a header row.
export type HtmlRow = { attrs: HtmlAttrs, cells: { string }, is_th_only: boolean }

--- VTOP's HTML, scanned without building a DOM. Attribute names are in lower case, values decoded.
declare html: {
	--- Maps field names to one-based column indices using normalized header aliases.
	columns: (cells: { string }, schema: { [string]: { string } }) -> { [string]: number },
	has_class: (attrs: { [string]: string }, class_name: string) -> boolean,
	input_value: (src: string, name_or_id: string) -> string?,
	select_options: (src: string, name_or_id: string) -> { { value: string, label: string, selected: boolean } },
	--- The outer tables. Call it on a table's `inner` for those inside it.
	tables: (src: string) -> { HtmlElement },
	--- Rows with data cells, header rows left out.
	rows: (src: string) -> { HtmlRow },
	--- Every row, header rows too.
	rows_all: (src: string) -> { HtmlRow },
	--- The first `tag` in `src`.
	find_first: (src: string, tag: string) -> HtmlElement?,
	--- Every `tag` in `src` in order, not those inside another match.
	find_all: (src: string, tag: string) -> { HtmlElement },
	--- Text with every run of whitespace as one space.
	word_text: (src: string) -> string,
	--- Text with tabs and newlines dropped and inner spaces kept.
	compact_text: (src: string) -> string,
	--- The first piece of text that is not empty.
	first_text: (src: string) -> string?,
	--- A header cell in lower case, without a trailing `.` or `:`.
	normalize_header: (src: string) -> string,
	--- The column (from 1) of the first normalized header equal to one of `exact`, else holding one
	--- of `contains`. Find columns by name: VTOP moves them.
	find_header: (headers: { string }, exact: { string }, contains: { string }?) -> number?,
	decode_entities: (src: string) -> string,
	--- The arguments of the first call to `name` in inline script.
	js_call_args: (src: string, name: string) -> { string }?,
	--- The value of `var name = "..."` in inline script.
	js_var: (src: string, name: string) -> string?,
}

--- Dates and the clock. A day is a whole number, days since 1970-01-01 in India; a minute counts
--- from midnight there. The clock is the app's, so tests can set it.
declare time: {
	--- Minutes since midnight, or nil for an invalid clock.
	parse_clock: (s: string) -> number?,
	--- Epoch day for ISO, DD/MM/YYYY or DD-Mon-YYYY.
	parse_vtop_date: (s: string) -> number?,
	--- 24-hour HH:MM.
	format_clock: (minutes: number) -> string,
	now_ms: () -> number,
	now_secs: () -> number,
	ist_today: () -> number,
	--- Day and minute at `unix_ms`, or now.
	ist_day_and_minute: (unix_ms: number?) -> (number, number),
	ist_unix_ms: (day: number, minute: number) -> number,
	--- Raises on a date that does not exist.
	day_number: (day: number, month: number, year: number) -> number,
	--- Year, month, day.
	civil_date: (day: number) -> (number, number, number),
	--- `YYYY-MM-DD`.
	iso_date: (day: number) -> string,
	--- A `YYYY-MM-DD`, with anything after it ignored.
	parse_iso: (text: string) -> number?,
	--- 1 for Monday to 7 for Sunday.
	weekday: (day: number) -> number,
	days_in_month: (year: number, month: number) -> number?,
	--- 1 to 12, from the first three letters.
	parse_month: (name: string) -> number?,
	--- An HTTP date, which some VTOP forms want.
	http_date: (unix_secs: number) -> string,
}

declare text: {
	trim: (s: string) -> string,
	decimal: (s: string) -> number?,
	natural_key: (s: string) -> string,
	truncate_utf8: (s: string, max_bytes: number) -> string,
	url_encode: (text: string) -> string,
	--- `name=value&...` as a browser encodes a form, from `{ name, value }` pairs in order.
	form_encode: (pairs: { { string } }) -> string,
	base64_decode: (text: string) -> string,
	sha256_hex: (bytes: string) -> string,
	collapse_ws: (text: string) -> string,
}

declare json: {
	array: () -> any,
	object: () -> any,
	null: any,
	--- Raises past 8 MiB or 64 levels.
	encode: (value: any) -> string,
	decode: (text: string) -> any,
}

--- Structured logs; the flow id and account are added for you. Never log a student's data, or
--- anything that came out of a login page.
declare log: {
	debug: (message: string, fields: { [string]: any }?) -> (),
	info: (message: string, fields: { [string]: any }?) -> (),
	warn: (message: string, fields: { [string]: any }?) -> (),
}

--- Needs the `captcha` capability; nil without it.
declare captcha: {
	--- Reads the CAPTCHA in a `data:image/...;base64,` URL, on the phone. The text, or nil and why.
	solve: (data_url: string) -> (string?, string?),
}

--- A small store of this script's own, as JSON, written as one: 256 KiB in all. For what a script
--- worked out, not for VTOP pages (the app saves those) or settings (see `setting`).
declare store: {
	get: (key: string) -> any,
	--- Raises when full. nil removes the key.
	set: (key: string, value: any) -> (),
	keys: () -> { string },
}

--- Another module of this pack by its path, as `import("shared/attendance")`. It runs once; the table
--- it returns is frozen. Raises on a cycle or a path outside the pack.
declare function import(path: string): any

-- Fetching pages ---------------------------------------------------------------------------------

--- A password, token or code that stays in Rust. A script can put one in a form and nothing else: it
--- has no text, and logging it or encoding it as JSON raises.
declare extern type SecretHandle with
end

--- What a form field can hold. Numbers are sent as whole when they are.
export type FormValue = string | number | boolean | SecretHandle

--- `{ name, value }` pairs, sent in this order.
export type Form = { { FormValue } }

--- One answer. Redirects are not followed: a 3xx comes back with its `location`. Cookies are kept by
--- the host and never shown.
export type HttpResponse = {
	status: number,
	url: string,
	location: string?,
	body: string,
}

export type RequestOptions = {
	--- Sent as `multipart/form-data`.
	multipart: boolean?,
}

--- A signed-in read of VTOP. Each request waits for its answer. A lost session, an outage page and a
--- dead connection never come back as an answer: the host ends the fetch and may start it again.
export type VtopReadCtx = {
	semester: string?,
	--- The page's own arguments, as `args` names them.
	args: { [string]: string },
	now_secs: number,
	csrf: SecretHandle,
	regno: SecretHandle,
	--- `path` starts with `/vtop/`; the host adds the rest.
	get: (self: VtopReadCtx, path: string) -> HttpResponse,
	--- For pages VTOP only serves to a POST. Never for something that changes VTOP.
	post: (self: VtopReadCtx, path: string, form: Form, options: RequestOptions?) -> HttpResponse,
}

export type ChangeKind =
	"attendance"
	| "marks"
	| "timetable"
	| "exams"
	| "grades"
	| "outing"
	| "files"
	| "calendar"

--- The value that moved, drawn as "78% to 73%".
export type ChangeDelta = {
	--- nil when the value is new.
	before: string?,
	after: string,
	--- Which value it is, as "CAT-2", or what the move means, as "Below 75%".
	label: string?,
	tone: "neutral" | "positive" | "warning" | "danger",
}

--- One change for the inbox and notifications. The host adds its id, time and semester.
export type ChangeDraft = {
	kind: ChangeKind,
	title: string,
	body: string,
	--- As "CSE4007.theory", to open that course.
	course_key: string?,
	--- Bad news the student should act on.
	urgent: boolean?,
	delta: ChangeDelta?,
}

export type VtopPageSpec<T> = {
	--- Its name everywhere: saved files, queues, logs. Never rename one that has shipped.
	name: string,
	--- For the student: "Waiting for Marks to finish".
	title: string,
	--- Names of `ctx.args`. Each set of values is saved on its own.
	args: { string }?,
	--- One copy for all semesters. Otherwise each has its own.
	any_semester: boolean?,
	--- Raise it when `parse` returns another shape: older saved pages are then parsed again.
	version: number,
	--- Fetches, and returns the HTML to save.
	fetch: (ctx: VtopReadCtx) -> string | { string },
	--- Reads the HTML, saved or fresh, into plain data. No requests.
	parse: (raw: any, args: { [string]: string }) -> T,
	--- True when there is nothing yet, so a saved page is not replaced by VTOP's empty one.
	is_empty: ((data: T) -> boolean)?,
	--- What changed, for the inbox. Not called for the first fetch. Annotate both parameters.
	diff: ((before: T, after: T) -> { ChangeDraft })?,
}

--- A page of VTOP, fetched, saved, watched and checked for changes by the app.
declare function page<T>(spec: VtopPageSpec<T>): VtopPageSpec<T>
declare function vtop_page<T>(spec: VtopPageSpec<T>): VtopPageSpec<T>

--- Signing in to VTOP. The password and codes are handles throughout.
export type AuthCtx = {
	username: SecretHandle,
	password: SecretHandle,
	now_secs: number,
	get: (self: AuthCtx, path: string) -> HttpResponse,
	post: (self: AuthCtx, path: string, form: Form, options: RequestOptions?) -> HttpResponse,
	--- Turns a token read from a page into a handle. Do it at once.
	seal: (self: AuthCtx, text: string) -> SecretHandle,
	--- Shows the code sheet, or lets auto-fill answer. Waits; nil when the student gives up.
	ask_otp: (self: AuthCtx, prompt: { message: string, issued_at: number }) -> SecretHandle?,
}

export type AuthOutcome =
	{ type: "signed_in", csrf: SecretHandle, regno: SecretHandle }
	--- VTOP refused the password: the app stops trying and asks for it.
	| { type: "bad_password", message: string }
	--- Tried again with a new CAPTCHA.
	| { type: "captcha_refused" }
	| { type: "cancelled" }
	| { type: "failed", message: string }

export type AuthFlowSpec = {
	name: string,
	run: (ctx: AuthCtx) -> AuthOutcome,
}

--- Needs the `auth` capability.
declare function auth_flow(spec: AuthFlowSpec): AuthFlowSpec

--- VITian, the backup source. The host signs in, encrypts each call and decrypts its answer.
export type VitianCtx = {
	semester: string?,
	args: { [string]: string },
	now_secs: number,
	call: (self: VitianCtx, endpoint: string, body: { [string]: any }?) -> any,
}

export type VitianSourceSpec<T> = {
	--- The `vtop_page` it stands in for, whose data it returns.
	page: string,
	--- nil when VITian does not have it.
	fetch: (ctx: VitianCtx) -> T?,
}

declare function vitian_source<T>(spec: VitianSourceSpec<T>): VitianSourceSpec<T>

--- A public page. There is no account here, so nothing of the student's can be sent.
export type PublicCtx = {
	args: { [string]: string },
	now_secs: number,
	--- `https` only, and only to hosts in the pack's `hosts` capability.
	get: (self: PublicCtx, url: string) -> HttpResponse,
}

export type PublicSourceSpec<T> = {
	name: string,
	title: string,
	args: { string }?,
	version: number,
	--- How long a copy stays fresh.
	max_age_hours: number,
	fetch: (ctx: PublicCtx) -> string | { string },
	parse: (raw: any, args: { [string]: string }) -> T,
}

declare function public_source<T>(spec: PublicSourceSpec<T>): PublicSourceSpec<T>

-- Screens ----------------------------------------------------------------------------------------

--- A colour role. `accent` is live or selected, `lab` sets labs apart from theory, the others are
--- states. Design: `AppTheme.tones`.
--- `quiet` is the grey of what has no state yet, as a class not posted.
export type Tone = "neutral" | "accent" | "success" | "warning" | "danger" | "lab" | "quiet"

--- A step of the spacing scale. Design: `Space`.
export type Gap = "none" | "xs" | "sm" | "md" | "lg" | "xl" | "xxl"

--- A Material 3 type role. Design: `MaterialTheme.typography`.
export type TextStyle =
	"display_large"
	| "display_medium"
	| "display_small"
	| "headline_large"
	| "headline_medium"
	| "headline_small"
	| "title_large"
	| "title_medium"
	| "title_small"
	| "body_large"
	| "body_medium"
	| "body_small"
	| "label_large"
	| "label_medium"
	| "label_small"

export type Align = "start" | "center" | "end"

--- A Lucide icon in kebab case, as "book-open": only those the app draws. The engine refuses any
--- other. Kept in step with `KNOWN_ICONS` in `rust/vmate-domain/src/ui_ir.rs`.
export type Icon =
	"arrow-down"
	| "arrow-down-right"
	| "arrow-left"
	| "arrow-left-right"
	| "arrow-right"
	| "arrow-up"
	| "arrow-up-down"
	| "arrow-up-right"
	| "at-sign"
	| "award"
	| "badge-check"
	| "ban"
	| "banknote"
	| "bed"
	| "bed-double"
	| "bell"
	| "bell-off"
	| "bell-ring"
	| "book"
	| "book-open"
	| "book-open-check"
	| "book-open-text"
	| "book-x"
	| "bookmark"
	| "bookmark-plus"
	| "bot"
	| "briefcase"
	| "bug"
	| "building"
	| "building-2"
	| "bus"
	| "cake"
	| "calculator"
	| "calendar"
	| "calendar-check"
	| "calendar-clock"
	| "calendar-days"
	| "calendar-minus"
	| "calendar-off"
	| "calendar-plus"
	| "calendar-range"
	| "calendar-x"
	| "camera"
	| "car"
	| "chart-column"
	| "chart-line"
	| "chart-pie"
	| "check"
	| "check-check"
	| "chevron-down"
	| "chevron-left"
	| "chevron-right"
	| "chevron-up"
	| "chevrons-down"
	| "chevrons-up-down"
	| "circle"
	| "circle-alert"
	| "circle-check"
	| "circle-dot"
	| "circle-minus"
	| "circle-pause"
	| "circle-user"
	| "circle-x"
	| "clipboard"
	| "clipboard-list"
	| "clock"
	| "cloud"
	| "cloud-download"
	| "cloud-off"
	| "cloud-rain"
	| "code-xml"
	| "coffee"
	| "columns-3"
	| "construction"
	| "contact"
	| "cookie"
	| "copy"
	| "crown"
	| "database"
	| "door-open"
	| "dot"
	| "download"
	| "dumbbell"
	| "ellipsis"
	| "ellipsis-vertical"
	| "external-link"
	| "eye"
	| "eye-off"
	| "file"
	| "file-braces"
	| "file-code"
	| "file-plus"
	| "file-spreadsheet"
	| "file-text"
	| "file-x"
	| "files"
	| "fingerprint-pattern"
	| "flag"
	| "flame"
	| "flask-conical"
	| "folder-archive"
	| "folder-down"
	| "folder-open"
	| "footprints"
	| "forward"
	| "funnel"
	| "gauge"
	| "gift"
	| "github"
	| "globe"
	| "graduation-cap"
	| "grip-vertical"
	| "hash"
	| "heart"
	| "history"
	| "hourglass"
	| "house"
	| "id-card"
	| "image"
	| "image-plus"
	| "inbox"
	| "indian-rupee"
	| "info"
	| "instagram"
	| "key-round"
	| "key-square"
	| "keyboard"
	| "languages"
	| "laptop"
	| "layers"
	| "layout-grid"
	| "leaf"
	| "library"
	| "lightbulb"
	| "link"
	| "list"
	| "list-todo"
	| "locate-fixed"
	| "lock"
	| "lock-keyhole"
	| "log-in"
	| "log-out"
	| "luggage"
	| "mail"
	| "mail-check"
	| "map-pin"
	| "medal"
	| "megaphone"
	| "message-circle"
	| "message-square"
	| "message-square-text"
	| "microscope"
	| "minimize-2"
	| "minus"
	| "monitor"
	| "moon"
	| "music"
	| "network"
	| "notebook-pen"
	| "package"
	| "palette"
	| "panel-bottom"
	| "paperclip"
	| "party-popper"
	| "pause"
	| "pen-line"
	| "pencil"
	| "pencil-line"
	| "percent"
	| "phone"
	| "pin"
	| "pizza"
	| "plane"
	| "play"
	| "plus"
	| "pointer"
	| "presentation"
	| "printer"
	| "puzzle"
	| "qr-code"
	| "radio"
	| "receipt"
	| "refresh-ccw"
	| "refresh-cw"
	| "repeat"
	| "reply"
	| "rocket"
	| "rotate-ccw"
	| "rotate-cw"
	| "route"
	| "save"
	| "scale"
	| "scan"
	| "scan-face"
	| "school"
	| "search"
	| "send-horizontal"
	| "server"
	| "server-crash"
	| "settings"
	| "shapes"
	| "share"
	| "share-2"
	| "sheet"
	| "shield"
	| "shield-check"
	| "shield-x"
	| "sigma"
	| "signature"
	| "sliders-horizontal"
	| "smartphone"
	| "smile"
	| "snowflake"
	| "soup"
	| "sparkles"
	| "split"
	| "square-activity"
	| "square-check-big"
	| "star"
	| "stethoscope"
	| "sun"
	| "sun-medium"
	| "sun-moon"
	| "sunrise"
	| "sunset"
	| "tag"
	| "target"
	| "thermometer"
	| "thumbs-down"
	| "thumbs-up"
	| "ticket"
	| "timer"
	| "timer-off"
	| "trash"
	| "trash-2"
	| "trending-down"
	| "trending-up"
	| "triangle-alert"
	| "trophy"
	| "umbrella"
	| "undo-2"
	| "unlink"
	| "unplug"
	| "user"
	| "user-check"
	| "user-plus"
	| "user-round"
	| "user-x"
	| "users"
	| "utensils"
	| "utensils-crossed"
	| "vibrate"
	| "volleyball"
	| "wallet"
	| "wallpaper"
	| "wand-sparkles"
	| "wifi"
	| "wrench"
	| "x"
	| "zap"
	| "zoom-in"

--- What an interaction sends to `update`: a name, with `arg` for which item. A plain string is a name.
export type Action = string | { name: string, arg: string? }

export type Kv = { key: string, value: string }

--- What a page of data is doing. `T` is what the page's `parse` returns.
export type PageView<T> =
	{ status: "loading" }
	| { status: "ready", data: T, updated_at: number, refreshing: boolean }
	| { status: "failed", message: string }

export type ScreenCtx = {
	--- Optional per-course and per-meeting results. See SCRIPT_ENGINE.md for keys.
	analytics: { [string]: any },
	--- What a detail screen was opened for.
	item: string?,
	--- The semester the student picked.
	semester: string?,
	--- When this render began. For a clock that runs, use `ui.countdown` or a `clock` span bar.
	now_ms: number,
	today: number,
	--- Every page in `pages`, by name.
	pages: { [string]: PageView<any> },
	--- The script's settings, by key, defaults filled in.
	settings: { [string]: any },
	--- The student wants worked-out numbers and advice, not only what VTOP says.
	insights: boolean,
	--- The demo account: nothing can be sent.
	demo: boolean,
}

--- What the student did. `action` is the node's own, always with its `name`.
export type UiEvent =
	{ type: "action", action: { name: string, arg: string? } }
	| { type: "text", action: { name: string, arg: string? }, value: string }
	--- A slider, stepper or day.
	| { type: "number", action: { name: string, arg: string? }, value: number }
	| { type: "toggle", action: { name: string, arg: string? }, on: boolean }
	--- A choice, by its id, or a pager's page, by its key.
	| { type: "select", action: { name: string, arg: string? }, id: string }
	--- Pulled to refresh on a `ui.page` that names no page.
	| { type: "refresh" }
	--- An effect with this `id` ended. `error` can be shown as it is.
	| { type: "effect_done", id: string, ok: boolean, error: string? }

export type HapticStyle = "tick" | "confirm" | "reject" | "threshold" | "long_press" | "open"

export type SettingValue =
	{ type: "bool", on: boolean }
	| { type: "number", value: number }
	| { type: "text", value: string }

declare function watch_page(props: { page: string, args: { Kv }? }): Effect
declare function refresh_page(props: { page: string, args: { Kv }? }): Effect
declare function unwatch_page(props: { page: string, args: { Kv }? }): Effect

--- What a screen asks of the host, which may refuse it or ask the student first.
export type Effect =
	{ type: "refresh_page", page: string, args: { Kv }? }
	--- Follows a page that `pages` does not name, as one for a picked item.
	--- Mark a recorded absence in the watched history. Index is one-based.
	| { type: "toggle_pending", day: number, index: number? }
	| { type: "watch_page", page: string, args: { Kv }? }
	| { type: "unwatch_page", page: string, args: { Kv }? }
	| { type: "set_setting", key: string, value: SettingValue }
	| { type: "open_detail", screen: string, item: string, title: string }
	| { type: "open_route", route: string }
	--- `https`, `mailto` and `tel` only.
	| { type: "open_url", url: string }
	| { type: "copy", text: string }
	| { type: "toast", title: string, message: string?, tone: Tone? }
	| { type: "haptic", style: HapticStyle }
	--- Changes something on VTOP. The host shows `summary` and sends it only if the student confirms.
	--- `effect_done` comes once VTOP has answered: show the result then, never before.
	| {
		type: "propose_write",
		id: string,
		write: string,
		title: string,
		summary: { Kv },
		fields: { Kv },
	}
	--- Saves a VTOP file to the student's download folder.
	| { type: "download_file", id: string, path: string, name: string }

--- One node of the tree, made by `ui`. Opaque: build it again, never change it.
declare extern type UiNode with
end

--- `false` is skipped, so `late and ui.badge({ ... })` reads well.
export type Children = { UiNode | false }

export type ScreenGroup = "academics" | "campus" | "tools" | "hidden"

export type ScreenSpec<S> = {
	--- Its route, settings key and log source. Never rename one that has shipped.
	id: string,
	title: string,
	icon: Icon,
	--- Its list in More; `hidden` is opened only by its route.
	group: ScreenGroup,
	order: number?,
	--- Opens for one item, in `ctx.item`.
	detail: boolean?,
	--- Draws its own bars and insets, and is never a tab.
	full_screen: boolean?,
	--- Pages followed while the screen is open. Each change renders again.
	pages: { string }?,
	--- The first state. Keep it to plain data: it is saved when the app is closed or the pack updated.
	init: (ctx: ScreenCtx) -> S,
	--- The next state, and what to ask of the host: `return state, nil` for nothing.
	update: (state: S, event: UiEvent, ctx: ScreenCtx) -> (S, { Effect }?),
	--- The screen for a state. Within 4 ms: work heavy data out in the page's `parse`.
	view: (state: S, ctx: ScreenCtx) -> UiNode,
}

declare function screen<S>(spec: ScreenSpec<S>): ScreenSpec<S>

export type WidgetCtx = {
	now_ms: number,
	today: number,
	pages: { [string]: PageView<any> },
	settings: { [string]: any },
}

export type WidgetRow = { title: string, supporting: string?, at: string?, tone: Tone? }

--- A home-screen widget. The launcher draws it, so it is a short summary and not `ui` nodes.
export type WidgetView = {
	title: string,
	--- One large figure.
	value: string?,
	rows: { WidgetRow }?,
	--- In place of rows when there are none.
	empty: string?,
	--- Opened by a tap.
	route: string?,
	--- When to draw it again, if no page changes first.
	next_ms: number?,
}

export type WidgetSpec = {
	id: string,
	title: string,
	pages: { string },
	view: (ctx: WidgetCtx) -> WidgetView,
}

declare function widget(spec: WidgetSpec): WidgetSpec

--- A live card on the lock screen. The system runs its clock.
export type LiveCardView = {
	title: string,
	text: string,
	icon: Icon,
	tone: Tone?,
	--- The progress runs between these.
	from_ms: number,
	to_ms: number,
	route: string?,
}

export type LiveCardSpec = {
	id: string,
	title: string,
	pages: { string },
	--- nil takes the card down. Called at `to_ms`, and when a page changes.
	view: (ctx: WidgetCtx) -> LiveCardView?,
}

declare function live_card(spec: LiveCardSpec): LiveCardSpec

-- Settings ---------------------------------------------------------------------------------------

declare extern type Setting with
end

--- One row each in Settings, as the app's own rows look. `key` is how it is saved: never rename one
--- that has shipped. Settings read before the first frame (theme, size) are the app's and not here.
declare setting: {
	bool: (spec: { key: string, title: string, note: string?, icon: Icon?, default: boolean }) -> Setting,
	number: (
		spec: {
			key: string,
			title: string,
			note: string?,
			icon: Icon?,
			default: number,
			min: number,
			max: number,
			step: number?,
			unit: string?,
		}
	) -> Setting,
	choice: (
		spec: {
			key: string,
			title: string,
			note: string?,
			icon: Icon?,
			default: string,
			options: { { id: string, label: string } },
		}
	) -> Setting,
	--- Not for passwords or tokens: settings are saved as plain text.
	text: (
		spec: {
			key: string,
			title: string,
			note: string?,
			icon: Icon?,
			default: string,
			max_chars: number?,
		}
	) -> Setting,
}

--- A page of Settings: `main` is Settings itself, the others open from a row.
export type SettingsPage =
	"main"
	| "notifications"
	| "appearance"
	| "insights"
	| "calendar_apps"
	| "mess_downloads"
	| "advanced"
	| "developer"

--- One rounded group of rows. A `ui` node sits beside the settings, as a row that opens a page.
export type SettingGroup = {
	page: SettingsPage,
	title: string?,
	footer: string?,
	items: { Setting | UiNode },
}

--- What `settings.luau` returns: every group, in order.
export type SettingGroups = { SettingGroup }

-- UI ---------------------------------------------------------------------------------------------

--- Props every node takes.
--- Room around a node in dp, 0 to 64: one number for every side, or the sides by name. `x` is
--- start and end, `y` top and bottom; a named side overrides them.
export type Pad = number | { x: number?, y: number?, start: number?, top: number?, ["end"]: number?, bottom: number? }

export type NodeProps = {
	--- Which sibling this is, between renders: its scroll, focus and animation follow the key.
	--- Required, not empty and unique for every child of a `lazy_list` or `pager`, and for any
	--- siblings made in a loop. Use an id of the data, never its position.
	key: string?,
	--- Takes the room its siblings leave.
	grow: boolean?,
	--- Its share of that room beside other growing siblings, as a bar split by count; implies
	--- `grow`.
	share: number?,
	--- The box it is drawn in, inside `pad`: see `Frame`.
	frame: Frame?,
	--- Exact room around the node, in place of the inset the shell gives a node at the screen's
	--- edge. On a `lazy_list` it is the room inside the scroll, around the rows. Use it with a
	--- `spacer` to match a native layout to the dp; `gap` is enough elsewhere.
	pad: Pad?,
}

--- What fills a frame. `card`, `surface`, `low`, `container`, `high` and `highest` are the
--- theme's surfaces; `veil` is the ink around it at 12%, as a row on a tinted card; `ink` is that
--- ink itself, and what is in it is written in the fill around it, to turn a chip over on a solid
--- card; `accent` is the accent, solid; `tonal` and `faded` are a tonal button, live and off.
export type Fill = "card" | "surface" | "low" | "container" | "high" | "highest" | "veil" | "ink" | "accent" | "tonal" | "faded"
--- A frame's outline from the theme: its corner scale, the cookie, and its two badge shapes.
export type Shape = "pill" | "small" | "medium" | "large" | "large_increased" | "extra_large" | "extra_large_increased"
	| "tile" | "card" | "dialog" | "cookie" | "hero_badge" | "icon_badge"
--- The box a node is drawn in. A `tone` fills it with the tone's tint, or its base when `solid`,
--- over `fill`. What is in it is written in the fill's ink: leave a text's tone out to take it.
--- Sizes are dp, up to 480; `inset` is the room inside, written like `pad`. `center` centres
--- what is in it, which is then only as big as itself. In a `joined` row or column a frame
--- without a `shape` takes its place's.
export type Frame = {
	fill: Fill?, tone: Tone?, solid: boolean?, shape: Shape?, inset: Pad?,
	width: number?, height: number?, min_height: number?, center: boolean?,
	on_press: Action?,
	--- Read out for the press.
	label: string?,
	--- An outline in the tone, as an open slot beside filled ones.
	border: Tone?,
}
--- Children whose frames meet, as a connected button group: the ends round by `outer` dp, the
--- seams by `inner`.
export type Joined = { outer: number, inner: number }

export type PageProps = NodeProps & {
	--- A page in the screen's `pages` to follow: its skeleton, problem and age are the page's.
	page: string?,
	--- Every page it follows, when there are more. `page` leads; without it, the first does.
	pages: { string }?,
	pull_to_refresh: boolean?,
	--- The semester picker above it, which stays while the page loads or fails.
	semester: boolean?,
	--- Buttons of the top bar.
	trailing: Children?,
}
export type LazyListProps = NodeProps & { gap: Gap? }
--- `label` is read out for the whole, in place of its children's own.
--- `space` is an exact gap in dp (0 to 64), over `gap`.
export type ColumnProps = NodeProps & { gap: Gap?, space: number?, joined: Joined?, align: Align?, label: string? }
--- `scrolls` scrolls sideways when the children do not fit, in place of wrapping.
export type RowProps = NodeProps & { gap: Gap?, space: number?, joined: Joined?, align: Align?, wrap: boolean?, scrolls: boolean?, label: string? }
export type SectionCardProps = NodeProps & {
	title: string?,
	subtitle: string?,
	on_press: Action?,
	label: string?,
	trailing: UiNode?,
}
export type SectionHeaderProps = NodeProps & {
	title: string,
	--- Stays on top while its section scrolls. Only as a direct child of a `lazy_list`.
	sticky: boolean?,
	trailing: UiNode?,
}
export type ListGroupProps = NodeProps & {
	title: string?,
	--- A short note at the title's end, as a count.
	title_end: string?,
	footer: string?,
}
export type PagerProps = NodeProps & {
	--- The key of the page shown.
	selected: string,
	on_select: Action?,
}
export type RevealProps = NodeProps & { open: boolean }

--- A piece of a text in its own weight, tone (`deep` for the tone's deep shade), size or
--- letter spacing.
export type TextRun = { text: string, weight: Weight?, tone: Tone?, deep: boolean?, size: number?, tracking: number? }
export type Weight = "regular" | "medium" | "semi_bold" | "bold" | "extra_bold"
export type TextProps = NodeProps & {
	--- Leave it out with `runs`.
	text: string?,
	--- Pieces in their own look, in place of `text`.
	runs: { TextRun }?,
	style: TextStyle?,
	--- `neutral` is muted.
	tone: Tone?,
	emphasized: boolean?,
	align: Align?,
	max_lines: number?,
	--- A search to mark in the text.
	highlight: string?,
	--- Digits that roll to a new value.
	roll: boolean?,
	--- Read out as a heading.
	heading: boolean?,
	--- Tabular figures, so digits line up. On unless `false`; turn it off for prose, where
	--- tabular spaces read wide.
	nums: boolean?,
	--- The colour's opacity, 0 to 1: a secondary line on a tinted card is 0.82.
	alpha: number?,
	--- The tone's deep shade, as on its own tint, in place of its base.
	deep: boolean?,
	--- A weight over the style's own.
	weight: Weight?,
	--- Size and letter spacing in sp over the style's (6 to 96, -8 to 8), and line height as a
	--- multiple of the size (0.5 to 3).
	size: number?,
	tracking: number?,
	leading: number?,
}
export type IconProps = NodeProps & {
	icon: Icon,
	tone: Tone?,
	circle: boolean?,
	--- Read out. Leave it out for decoration.
	label: string?,
	--- In dp, 8 to 64; 16 when nil.
	size: number?,
}
export type BadgeProps = NodeProps & {
	label: string,
	tone: Tone?,
	icon: Icon?,
	solid: boolean?,
	--- A state, as "Approved", in place of a plain pill.
	chip: boolean?,
	--- Animated 62dp numeric badge for short labels such as "85%". Overrides chip and icon.
	--- Neutral draws a circle, warning a sun, danger a burst, other tones a cookie. Use solid for emphasis.
	status: boolean?,
	--- Turned over: filled with the ink around it and written in the fill around it, as a chip on
	--- a solid card.
	inverse: boolean?,
}
--- `fill` replaces its tint, as `card` on a tinted card.
export type KindChipProps = NodeProps & { course: "theory" | "lab" | "project", fill: Fill? }
export type StatTileProps = NodeProps & { value: string, label: string, tone: Tone?, icon: Icon? }
export type TileProps = NodeProps & {
	title: string,
	text: string,
	icon: Icon,
	primary: boolean?,
	on_press: Action?,
}
export type GroupItemProps = NodeProps & {
	title: string,
	supporting: string?,
	icon: Icon?,
	tone: Tone?,
	--- A short value at its end.
	value: string?,
	chevron: boolean?,
	--- Lights the icon, for a row whose setting is on.
	on: boolean?,
	highlight: boolean?,
	disabled: boolean?,
	--- A long press copies `value`.
	copy: boolean?,
	--- `value` is masked until tapped.
	secret: boolean?,
	on_press: Action?,
	--- In place of the icon.
	lead: UiNode?,
	trailing: UiNode?,
	below: UiNode?,
}
export type InfoRowProps = NodeProps & {
	icon: Icon,
	text: string,
	label: string?,
	tone: Tone?,
	--- What its copy button copies. Without it there is no button.
	copy: string?,
	on_press: Action?,
}
export type CalloutProps = NodeProps & {
	icon: Icon,
	text: string,
	title: string?,
	tone: Tone?,
	below: UiNode?,
}
export type HeroProps = NodeProps & {
	title: string,
	subtitle: string?,
	mood: ("calm" | "live" | "celebrate" | "caution" | "urgent")?,
}
export type EmptyStateProps = NodeProps & {
	icon: Icon,
	title: string,
	message: string?,
	below: UiNode?,
}
export type UpdatedLineProps = NodeProps & {
	--- Unix seconds. Without it, the age of the page that `ui.page` follows.
	updated_at: number?,
	refreshing: boolean?,
}

export type ButtonProps = NodeProps & {
	label: string,
	style: ("primary" | "tonal" | "outline" | "ghost" | "danger")?,
	icon: Icon?,
	small: boolean?,
	disabled: boolean?,
	--- What its action is doing. Set `busy` while an effect runs and `done` only once it has worked.
	phase: ("idle" | "busy" | "done")?,
	busy_label: string?,
	done_label: string?,
	on_press: Action,
}
export type IconButtonProps = NodeProps & {
	icon: Icon,
	--- Read out.
	label: string,
	style: ("plain" | "tonal" | "outline" | "filled")?,
	disabled: boolean?,
	--- A 24 dp icon, as a top bar's own; a new icon turns in.
	large: boolean?,
	on_press: Action,
}
export type ChoiceChipProps = NodeProps & {
	label: string,
	selected: boolean,
	icon: Icon?,
	disabled: boolean?,
	on_press: Action,
}
export type ChoiceOption = { id: string, label: string, icon: Icon?, badge: number? }
export type ConnectedChoiceProps = NodeProps & {
	options: { ChoiceOption },
	selected: string,
	icon_only: boolean?,
	--- Only the selected button shows its label when they do not all fit.
	label_on_selected: boolean?,
	--- The key of a `ui.pager` whose swipe the pill follows.
	pager: string?,
	on_select: Action,
}
export type ToggleProps = NodeProps & {
	--- Read out.
	label: string,
	on: boolean,
	disabled: boolean?,
	on_change: Action,
}
export type SliderProps = NodeProps & {
	--- Read out.
	label: string,
	value: number,
	min: number,
	max: number,
	step: number?,
	disabled: boolean?,
	--- Sent once, when the finger lifts.
	on_change: Action,
}
export type StepperProps = NodeProps & {
	label: string,
	value: number,
	min: number,
	max: number,
	on_change: Action,
}
export type TextFieldProps = NodeProps & {
	label: string,
	--- Keep what `on_change` sends and give it back here.
	value: string,
	placeholder: string?,
	--- There is no password kind: use the app's own sign-in.
	input: ("text" | "number" | "email" | "phone" | "search")?,
	multiline: boolean?,
	error: string?,
	max_chars: number?,
	disabled: boolean?,
	on_change: Action,
}
export type DayPickerProps = NodeProps & {
	label: string,
	day: number?,
	--- The first and last day that can be picked.
	first: number,
	last: number,
	error: string?,
	on_pick: Action,
}

export type SheetProps = NodeProps & {
	title: string?,
	--- Also stops half way up.
	half_stop: boolean?,
	--- Nine tenths of the screen high on the page's colour, with a slim handle, as a detail sheet;
	--- its children lay themselves out (a growing pager or list fills it).
	tall: boolean?,
	on_dismiss: Action,
}
--- One day of a `day_grid`: a tone, up to four `marks` under it or a `badge` such as "OD", and
--- a `corner` text or `icon` at its top end. `label` is read out and names the press.
export type DayCell = {
	day: number, tone: Tone?, marks: { Tone }?, badge: string?, corner: string?, icon: Icon?,
	label: string?, on_press: Action?,
}
export type NativeSlotProps = NodeProps & {
	slot: "semester_picker" | "insights_hint" | "invite_only" | "download_folder" | "faculty_sheet",
	--- For `faculty_sheet`, the employee id.
	arg: string?,
	--- Sent when the student closes a part that can close, as the faculty sheet: leave it out then.
	on_dismiss: Action?,
}

--- Minutes from midnight. Use a named action record for nested blocks.
export type TimeBlock = {
	start: number, ["end"]: number, title: string, subtitle: string,
	value: string, caption: string, tone: Tone, prefix: string?, icon: Icon?,
	--- Read out, in place of "title, start, value".
	label: string?,
	on_press: { name: string, arg: string? },
}
export type TimeColumn = { day: number, label: string, note: string?, blocks: { TimeBlock } }

export type ProgressBarProps = NodeProps & {
	--- 0 to 1, as are `threshold` (a tick to clear, as 75%) and `marker` (where it was before).
	value: number,
	tone: Tone?,
	threshold: number?,
	marker: number?,
	--- Read out.
	label: string?,
	--- In dp, 2 to 32; 6 when nil.
	height: number?,
	--- A track of the ink around it, as on a tinted card.
	veil: boolean?,
	--- Written under the threshold, as "75%".
	threshold_label: string?,
	--- Unix ms: a live wavy line in the ink around it, from `from_ms` to `to_ms`, over `value`.
	from_ms: number?,
	to_ms: number?,
}
export type PipsProps = NodeProps & { filled: number, total: number }
export type BarSpan = { from: number, to: number, fill: number?, tone: Tone? }
export type SpanBarProps = NodeProps & {
	spans: { BarSpan },
	--- The ends of the track, in the spans' own units.
	from: number,
	to: number,
	--- The track is today in minutes since midnight: marks the time now and fills up to it.
	clock: boolean?,
	--- Read out.
	label: string?,
}
export type MonthCell = { day: number, tone: Tone?, label: string? }
export type MonthGridProps = NodeProps & {
	--- The month's first day.
	first: number,
	--- Only days with something to show.
	cells: { MonthCell },
	selected: number?,
	on_select: Action?,
}
export type WeekCell = { day: number, count: number?, marked: boolean? }
export type WeekStripProps = NodeProps & {
	--- Swipe across the strip to request an adjacent week.
	on_previous: Action?,
	on_next: Action?,
	days: { WeekCell },
	selected: number,
	--- As in `connected_choice`.
	pager: string?,
	on_select: Action,
}
export type CountdownProps = NodeProps & {
	at_ms: number,
	--- "until it ends", not "until it starts".
	ends: boolean?,
	--- Sent once, on reaching it.
	on_reached: Action?,
}
export type ChartPoint = { label: string, value: number, tone: Tone? }
export type ChartProps = NodeProps & {
	chart: "line" | "bars" | "stack",
	points: { ChartPoint },
	--- The axis's ends. Without them it fits the points.
	min: number?,
	max: number?,
	--- Read out in place of the values.
	label: string?,
}

--- The nodes. Each comment names the component of `design/src/vitapmate/ui/` that draws it.
declare ui: {
	-- Structure and paging

	--- The root of a screen. Follows `page`: a skeleton while loading, the problem when nothing is
	--- saved, a toast when a refresh fails. Design: `PageScaffold`.
	page: (props: PageProps, children: Children) -> UiNode,
	--- A scrolling list that only builds what is on screen and clears the nav bar. Every child needs a
	--- key. Design: `LazyColumn`.
	lazy_list: (props: LazyListProps, children: Children) -> UiNode,
	--- Design: `Column`.
	column: (props: ColumnProps, children: Children) -> UiNode,
	--- Design: `Row`, or `FlowRow` with `wrap`.
	row: (props: RowProps, children: Children) -> UiNode,
	--- Design: `SectionCard`.
	section_card: (props: SectionCardProps, children: Children) -> UiNode,
	--- Design: `SectionHeader`.
	section_header: (props: SectionHeaderProps) -> UiNode,
	--- Rows in one rounded group, as in Settings. A child that is not a `group_item` sits in a block of
	--- its own. Design: `ListGroup`, `GroupSegment`.
	list_group: (props: ListGroupProps, children: Children) -> UiNode,
	--- One child a page, each with a key, swiped natively. Name it in a `connected_choice` or
	--- `week_strip` and their pill follows the finger. Design: `rememberSyncedPager`.
	pager: (props: PagerProps, children: Children) -> UiNode,
	--- Folds its children away while not open. Design: `AnimatedVisibility` on the theme's motion.
	reveal: (props: RevealProps, children: Children) -> UiNode,

	-- Data display

	--- Design: `Text`, `HighlightedText` with `highlight`, or `RollingText` with `roll`.
	text: (props: TextProps) -> UiNode,
	--- Design: `Icon`, or `IconCircle` with `circle`.
	icon: (props: IconProps) -> UiNode,
	--- A small pill of text. Design: `ToneBadge`, or `StatusChip` with `chip`.
	badge: (props: BadgeProps) -> UiNode,
	--- Theory, lab or project. Design: `KindChip`.
	kind_chip: (props: KindChipProps) -> UiNode,
	--- One figure and what it is. Design: `StatTile`.
	stat_tile: (props: StatTileProps) -> UiNode,
	--- A large tile to tap, two to a row. Design: `Tile`.
	tile: (props: TileProps) -> UiNode,
	--- A row of a `list_group`; with `copy`, a label and its value. Design: `GroupItem`,
	--- `TrailingValue`, `Chevron`, `FieldRow`.
	group_item: (props: GroupItemProps) -> UiNode,
	--- A fact with an icon. Design: `InfoRow`.
	info_row: (props: InfoRowProps) -> UiNode,
	--- A quiet tinted note. Design: `Callout`.
	callout: (props: CalloutProps) -> UiNode,
	--- The header of a screen, with the theme's watermark behind it. Design: `Modifier.heroCookie`.
	hero: (props: HeroProps, children: Children?) -> UiNode,
	--- Nothing to show, and why. Design: `EmptyState`.
	empty_state: (props: EmptyStateProps) -> UiNode,
	--- "Updated 5 min ago". Design: `UpdatedLine`, `UpdatedFooter`.
	updated_line: (props: UpdatedLineProps) -> UiNode,

	-- Controls and forms

	--- Design: `Button`, or `ActionButton` while `phase` is not `idle`.
	button: (props: ButtonProps) -> UiNode,
	--- Design: `IconAction`.
	icon_button: (props: IconButtonProps) -> UiNode,
	--- A filter that is on or off. Design: `ChoiceChip`.
	choice_chip: (props: ChoiceChipProps) -> UiNode,
	--- One of two to five, side by side. Sends `select`. Design: `ConnectedChoice`.
	connected_choice: (props: ConnectedChoiceProps) -> UiNode,
	--- Sends `toggle`. Design: `AppSwitch`.
	toggle: (props: ToggleProps) -> UiNode,
	--- Sends `number`. Design: `AppSlider`.
	slider: (props: SliderProps) -> UiNode,
	--- Minus, a whole number, plus. Sends `number`. Design: `Stepper` of the attendance calculator.
	stepper: (props: StepperProps) -> UiNode,
	--- Sends `text`. Design: `OutlinedTextField` on `rememberSyncedTextFieldState`.
	text_field: (props: TextFieldProps) -> UiNode,
	--- A field that opens a calendar. Sends `number`, a day. Design: `PickerField` and `DayPicker`.
	day_picker: (props: DayPickerProps) -> UiNode,

	-- Overlays and native slots

	--- Open while it is in the tree: on `on_dismiss`, leave it out. Design: `AppSheet`.
	sheet: (props: SheetProps, children: Children) -> UiNode,
	--- A part the app owns; the script only places it. Design: `SemesterPicker`, `InsightsHint`,
	--- `InviteOnlyView`, `DownloadFolderDialog`, `FacultySheet`.
	native_slot: (props: NativeSlotProps) -> UiNode,

	--- A rounded clickable column. Omit tone for a neutral card.
	--- `corner` picks its corners (a card's own when unset); `raised` fills an untoned one a
	--- step above what it is on, as a box in a sheet.
	panel: (props: NodeProps & {
		tone: Tone?, solid: boolean?, gap: Gap?, corner: ("large" | "extra_large" | "extra_large_increased")?,
		raised: boolean?, on_press: Action?,
	}, children: Children) -> UiNode,
	--- A short value and its caption, sized to fit.
	--- `label` is read out in place of "value, caption".
	--- `fill` puts it over a surface, or `ink` turns it over on a solid card.
	medallion: (props: NodeProps & { value: string, caption: string, large: boolean?, tone: Tone?, label: string?, fill: Fill? }) -> UiNode,
	--- Fraction in [0, 1] followed by a label and optional hint.
	--- `said` is read out as one, in place of the label and hint.
	ring_label: (props: NodeProps & { value: number, label: string, hint: string?, tone: Tone, backed: boolean?, centered: boolean?, said: string? }) -> UiNode,
	--- Equal widths. Each key is the caption below its value.
	metric_strip: (props: NodeProps & { metrics: { Kv } }) -> UiNode,
	--- A hairline across, `faint` on a card. Design: `HorizontalDivider`.
	divider: (props: NodeProps & { faint: boolean? }) -> UiNode,
	--- Connected info_row tiles. split_last puts the last two side by side at 3:2.
	fact_grid: (props: NodeProps & { split_last: boolean? }, children: Children) -> UiNode,
	--- A dashed connector between timeline rows, with a label and duration.
	timeline_gap: (props: NodeProps & { icon: Icon, label: string, hint: string, active: boolean?, done: boolean? }) -> UiNode,
	--- A shared vertical minute axis for dated columns.
	time_grid: (props: NodeProps & { columns: { TimeColumn } }) -> UiNode,
	--- First and last trim the rail. Children supply additional block content.
	timeline_row: (props: NodeProps & {
		block: TimeBlock, phase: "done" | "later" | "now" | "next",
		minute: number?, first: boolean, last: boolean, muted: boolean,
		--- No length or countdown under the times, as once the row says how it went.
		quiet: boolean?,
	}, children: Children) -> UiNode,

	-- Drawn and animated natively at the display's rate

	--- Design: `ProgressBar`, and `AttendanceLine` with `threshold` or `marker`.
	progress_bar: (props: ProgressBarProps) -> UiNode,
	--- A few of a few, as 2 of 5. Design: `Pips`.
	pips: (props: PipsProps) -> UiNode,
	--- Spans along one track: a day's classes or a course's weights. Design: `DayBar`, `WeightBar`.
	span_bar: (props: SpanBarProps) -> UiNode,
	--- Sends `number`, a day. Design: `MonthGrid`.
	month_grid: (props: MonthGridProps) -> UiNode,
	--- Sends `number`, a day. Design: `WeekStrip`.
	week_strip: (props: WeekStripProps) -> UiNode,
	--- Ticks by itself. Design: `Countdown`.
	countdown: (props: CountdownProps) -> UiNode,
	--- A circle filled `value` (0 to 1) round in the tone, `size` dp across (32) and `stroke` thick
	--- (4), on the tone's tint or a grey track when `grey`. Design: `CircularProgressIndicator`.
	ring: (props: NodeProps & { value: number, tone: Tone, size: number?, stroke: number?, grey: boolean? }) -> UiNode,
	--- One month (`first` is its first day) under weekday initials, sliding when it changes. A
	--- record dims weekends and rings today; `pick` outlines only the listed days, which can be
	--- pressed, and fades the rest; `square` gives rounded squares for pills.
	day_grid: (props: NodeProps & { first: number, cells: { DayCell }, pick: boolean?, square: boolean? }) -> UiNode,
	--- Empty room, `size` dp (0 to 64) high in a column or wide in a row. Design: `Spacer`.
	spacer: (props: NodeProps & { size: number }) -> UiNode,
	--- Design: `GpaTrend` for `line` and `GradeMix` for `stack`.
	chart: (props: ChartProps) -> UiNode,
	--- A drawing of your own. Design: `Modifier.drawWithCache`.
	draw: (props: DrawProps) -> UiNode,
}

-- Drawing and themes -----------------------------------------------------------------------------

--- A colour role of the theme in use.
export type DrawColor =
	"primary"
	| "on_primary"
	| "accent"
	| "success"
	| "warning"
	| "danger"
	| "lab"
	| "surface"
	| "card"
	| "on_surface"
	| "muted"
	| "outline"
	| "shadow"

--- 0 to 1 across and down the canvas, or dp with `unit = "dp"`.
export type DrawPoint = { x: number, y: number }

--- What drives an animation from 0 to 1.
export type AnimSource =
	--- Once every `period_ms`, over and over. Stands still when the student has motion reduced.
	{ type: "time", period_ms: number }
	--- The finger down on the surface, on the theme's spring.
	| { type: "press" }
	--- The node's `progress`, or the control's own.
	| { type: "progress" }
	--- A slider of the theme, over its range.
	| { type: "param", key: string }

--- Moves one property between `from` and `to`. Worked out natively each frame, never in Lua.
export type DrawAnim = {
	--- `alpha` times the layer's own; `translate_x` and `translate_y` in canvases, whatever the
	--- layer's `unit`; `scale`; `rotate` in degrees; `trim`, how much of a line or path is drawn. One
	--- animation each.
	prop: "alpha" | "translate_x" | "translate_y" | "scale" | "rotate" | "trim",
	source: AnimSource,
	from: number,
	to: number,
	--- `ping_pong` and `sine` go there and back.
	curve: ("linear" | "ease_out" | "ping_pong" | "sine")?,
	--- Added to the source, 0 to 1, so layers do not move as one.
	phase: number?,
}

--- Paint for every layer.
export type DrawPaint = {
	--- `primary` when left out.
	color: DrawColor?,
	--- 0 to 1; 1 when left out.
	alpha: number?,
	--- Draws the outline. Without it the shape is filled; a line or open path is then `thin`.
	stroke: ("hairline" | "thin" | "medium" | "bold")?,
	--- Along an outline: a line, an open path or a stroked shape. `solid` when left out.
	dash: ("solid" | "dashed" | "dotted")?,
	--- `canvas` (0 to 1, the default) or `dp`, which keeps a size whatever the screen: particles then
	--- drift in dp a second. In dp, a negative `x` or `y` counts in from the right or bottom edge:
	--- `x = -16` is 16 dp from it.
	unit: ("canvas" | "dp")?,
	anims: { DrawAnim }?,
}

declare extern type DrawLayer with
end

--- Layers back to front: at most 64, and 512 points over all of them.
export type DrawRecipe = { layers: { DrawLayer } }

export type DrawProps = NodeProps & {
	recipe: DrawRecipe,
	--- How many times as wide as it is high. It fills its parent's width.
	aspect: number,
	--- What `progress` animations read. The app animates to a new one.
	progress: number?,
	--- Read out. Leave it out for decoration.
	label: string?,
	on_press: Action?,
}

--- Shapes. Positions, widths and heights are 0 to 1 of the canvas. Radii, `corner` and `size` are 0
--- to 1 of its shorter side. Angles are degrees clockwise. With `unit = "dp"` they are all dp.
declare draw: {
	line: (shape: DrawPaint & { from: DrawPoint, to: DrawPoint }) -> DrawLayer,
	rect: (shape: DrawPaint & { x: number, y: number, w: number, h: number, corner: number? }) -> DrawLayer,
	circle: (shape: DrawPaint & { x: number, y: number, r: number }) -> DrawLayer,
	--- `smooth` curves through the points. Each costs one of the 512.
	path: (shape: DrawPaint & { points: { DrawPoint }, closed: boolean?, smooth: boolean? }) -> DrawLayer,
	--- A square grid, `columns` dots across, or `pitch_dp` apart with at most `columns` across.
	--- Costs `columns`.
	dot_grid: (shape: DrawPaint & { columns: number, r: number, pitch_dp: number? }) -> DrawLayer,
	--- `count` parallel lines, evenly over the canvas, or `pitch_dp` apart with at most `count`.
	--- Costs `count`.
	lines: (shape: DrawPaint & { count: number, angle: number?, pitch_dp: number? }) -> DrawLayer,
	--- Fills the canvas along `angle`, or from `from` to `to`; or out from the centre when `radial`,
	--- or from `center` as far as `radius`. Two stops or more; they bring their own colours.
	gradient: (
		shape: {
			stops: { { at: number, color: DrawColor, alpha: number? } },
			angle: number?,
			radial: boolean?,
			center: DrawPoint?,
			--- 0 to 1 of the shorter side, or dp.
			radius: number?,
			--- Both or neither, in place of `angle`.
			from: DrawPoint?,
			to: DrawPoint?,
			unit: ("canvas" | "dp")?,
			alpha: number?,
			anims: { DrawAnim }?,
		}
	) -> DrawLayer,
	--- Dots placed by `seed`. They drift `dx`, `dy` canvases (or dp) a second and wrap. Costs `count`.
	particles: (
		shape: DrawPaint & { count: number, seed: number, r: number, dx: number?, dy: number? }
	) -> DrawLayer,
	--- A watermark in the theme's font, centred on `x`, `y`.
	text_mark: (
		shape: DrawPaint & { text: string, x: number, y: number, size: number, angle: number? }
	) -> DrawLayer,

	--- An animation, checked at once. A literal record does as well.
	anim: (anim: DrawAnim) -> DrawAnim,
	--- Sources, as `source = draw.time(4000)`.
	time: (period_ms: number) -> AnimSource,
	param: (key: string) -> AnimSource,
	press: () -> AnimSource,
	progress: () -> AnimSource,
}

--- A colour a palette grows from: its hue in degrees (27 red, 142 green, 265 blue) and how vivid, 0 to
--- 1. The app makes light and dark schemes from it, so text stays readable.
export type ThemeSeed = { hue: number, chroma: number }

--- What a theme can draw behind. Design: `SurfaceRole`, the nav bar and `BadgeRole.Watermark`.
export type ThemeSurfaceRole =
	"card"
	| "panel"
	| "tile"
	| "tile_primary"
	| "chip"
	| "dialog"
	| "sheet"
	| "toast"
	| "top_bar"
	| "input"
	| "nav_bar"
	| "watermark"

--- The look as data. The scales multiply the app's own, 1 when left out, and are clamped.
export type ThemeRecipe = {
	--- Without it the student keeps their palette.
	seed: ThemeSeed?,
	--- For what is live or selected. Without it, the seed's.
	accent: ThemeSeed?,
	font: ("sans" | "mono" | "serif")?,
	motion: ("expressive" | "fluid" | "snappy" | "gentle")?,
	corner_scale: number?,
	border_scale: number?,
	shadow_scale: number?,
	density_scale: number?,
	surfaces: { { role: ThemeSurfaceRole, recipe: DrawRecipe } }?,
	--- Over the whole app; touches pass through.
	atmosphere: DrawRecipe?,
}

--- Where the theme is drawn now. An atmosphere on a `pure_black` screen lights pixels that were off,
--- so leave it out there or keep it faint; with `reduced_motion`, leave out `time` animations.
export type ThemeEnv = { dark: boolean, pure_black: boolean, reduced_motion: boolean }

export type ThemeSpec = {
	--- Never rename one that has shipped.
	id: string,
	title: string,
	tagline: string?,
	badge: string?,
	--- Sliders in Theme Studio. Bind one with a `param` animation to move it live.
	params: {
		{ key: string, label: string, default_value: number, min: number, max: number, unit: string? }
	}?,
	--- Called when the theme is picked, when a slider is let go, and when `env` changes, with each
	--- param's value.
	recipe: (params: { [string]: number }, env: ThemeEnv) -> ThemeRecipe,
}

--- Design: `ThemePack`, `DesignPreset`.
declare function theme(spec: ThemeSpec): ThemeSpec
