--!strict
-- Biometric: a day's face and fingerprint punches, newest first, as entries and exits with their place,
-- and where the student was last seen today. Design: `features/biometric`.

type Record = { serial: string, punch_date: string, punch_time: string, venue: string }
type Data = { records: { Record }, requested_date: string, update_time: number }

--- `day` is nil for today, so a screen left open past midnight moves on with it.
type State = { day: number? }

--- 2020-01-01: VTOP keeps nothing older.
local FIRST_DAY = 18262
--- Today, yesterday and the days before them as chips; older ones through the calendar.
local CHIP_DAYS = 5
--- The engine refuses a list over 512 children and a tree over 1,500 nodes: a punch is two.
local MAX_PUNCHES = 400

local WEEKDAYS = { "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday" }
local MONTHS = {
	"January",
	"February",
	"March",
	"April",
	"May",
	"June",
	"July",
	"August",
	"September",
	"October",
	"November",
	"December",
}

type Kind = "entry" | "exit" | "other"
type Punch = { minute: number?, seconds: number, time: string, kind: Kind, place: string, venue: string }

local LOOKS: { [Kind]: { label: string, tone: Tone, icon: Icon, mood: "celebrate" | "caution" | "live" } } = {
	entry = { label = "Entry", tone = "success", icon = "log-in", mood = "celebrate" },
	exit = { label = "Exit", tone = "warning", icon = "log-out", mood = "caution" },
	other = { label = "Punch", tone = "accent", icon = "scan-face", mood = "live" },
}

local function trim(text: string): string
	return (string.match(text, "^%s*(.-)%s*$") or "")
end

--- VTOP's "DD/MM/YYYY".
local function vtop_date(day: number): string
	local year, month, date = time.civil_date(day)
	return string.format("%02d/%02d/%04d", date, month, year)
end

local function long_date(day: number): string
	local _, month, date = time.civil_date(day)
	return `{WEEKDAYS[time.weekday(day)]}, {date} {MONTHS[month]}`
end

local function chip_label(day: number, today: number): string
	if day == today then
		return "Today"
	elseif day == today - 1 then
		return "Yesterday"
	end
	local _, _, date = time.civil_date(day)
	return `{string.sub(WEEKDAYS[time.weekday(day)], 1, 3)} {date}`
end

local function clock(minute: number): string
	local hour = minute // 60
	return string.format("%d:%02d %s", if hour % 12 == 0 then 12 else hour % 12, minute % 60, if hour < 12 then "AM" else "PM")
end

--- "MH2-FACE-OUT-3" is an exit from MH2; "AB2-412-FACE" a plain punch.
local function punch_of(record: Record): Punch
	local venue = trim(record.venue)
	local kind: Kind = "other"
	for token in string.gmatch(string.upper(venue), "%w+") do
		if token == "OUT" then
			kind = "exit"
			break
		elseif token == "IN" then
			kind = "entry"
		end
	end
	local parts = string.split(trim(record.punch_time), ":")
	local hour, minute = tonumber(parts[1]), tonumber(parts[2])
	local seconds = ((hour or 0) * 60 + (minute or 0)) * 60 + (tonumber(parts[3]) or 0)
	local ok = hour and minute and hour >= 0 and hour < 24 and minute >= 0 and minute < 60
	return {
		minute = if ok then (hour :: number) * 60 + (minute :: number) else nil,
		seconds = seconds,
		time = trim(record.punch_time),
		kind = kind,
		place = trim(string.split(venue, "-")[1]),
		venue = venue,
	}
end

local function at(punch: Punch): string
	return if punch.minute then clock(punch.minute) else punch.time
end

-- Parts of the screen ---------------------------------------------------------------------------

local function day_picker(day: number, today: number): UiNode
	local chips: Children = {}
	for ago = 0, CHIP_DAYS - 1 do
		local d = today - ago
		table.insert(chips, ui.choice_chip({
			key = tostring(ago),
			label = chip_label(d, today),
			selected = d == day,
			icon = if d == day then "check" else nil,
			on_press = { name = "day", arg = tostring(d) },
		}))
	end
	return ui.column({ gap = "xs" }, {
		ui.row({ gap = "sm", wrap = true }, chips),
		ui.day_picker({ label = "Pick a date", day = day, first = FIRST_DAY, last = today + 1, on_pick = "pick" }),
	})
end

--- Where the student was last seen: today as a place now, another day as its last punch.
local function status(latest: Punch, is_today: boolean, entries: number, exits: number): UiNode
	local look = LOOKS[latest.kind]
	local title, detail
	if is_today then
		if latest.kind == "entry" then
			title, detail = `Inside {latest.place}`, `since {at(latest)}`
		elseif latest.kind == "exit" then
			title, detail = `Out of {latest.place}`, `since {at(latest)}`
		else
			title, detail = `Last seen at {latest.place}`, at(latest)
		end
	else
		title = "Last punch"
		detail = `{if latest.kind == "exit" then "Exit" else "Entry"} at {latest.place}, {at(latest)}`
	end
	return ui.hero({ key = "status", title = title, subtitle = detail, mood = look.mood }, {
		ui.row({ gap = "sm" }, {
			ui.stat_tile({ value = tostring(entries), label = "In", icon = "log-in", tone = "success", grow = true }),
			ui.stat_tile({ value = tostring(exits), label = "Out", icon = "log-out", tone = "warning", grow = true }),
		}),
	})
end

local function punch_row(punch: Punch, key: string, insights: boolean): UiNode
	local look = if insights then LOOKS[punch.kind] else LOOKS.other
	return ui.group_item({
		key = key,
		title = if insights then `{look.label} · {punch.place}` else punch.venue,
		supporting = if insights then punch.venue else nil,
		icon = look.icon,
		tone = look.tone,
		value = at(punch),
	})
end

local function day_view(data: Data, day: number, today: number, insights: boolean): UiNode
	local punches: { Punch } = {}
	for _, record in data.records do
		table.insert(punches, punch_of(record))
	end
	table.sort(punches, function(a: Punch, b: Punch): boolean
		return a.seconds > b.seconds
	end)
	local rows: Children = {}
	local latest = punches[1]
	if not latest then
		table.insert(rows, ui.empty_state({ key = "empty", icon = "scan-face", title = "No punches", message = long_date(day) }))
	else
		local entries, exits = 0, 0
		for _, punch in punches do
			entries += if punch.kind == "entry" then 1 else 0
			exits += if punch.kind == "exit" then 1 else 0
		end
		if insights then
			table.insert(rows, status(latest, day == today, entries, exits))
		end
		local count = if insights
			then `{entries} in · {exits} out`
			else `{#punches} {if #punches == 1 then "punch" else "punches"}`
		local items: Children = {}
		local repeats: { [string]: number } = {}
		for i, punch in punches do
			if i > MAX_PUNCHES then
				break
			end
			-- Two punches can share a second and a gate.
			local id = `{punch.time}.{punch.venue}`
			local nth = (repeats[id] or 0) + 1
			repeats[id] = nth
			table.insert(items, punch_row(punch, `{id}.{nth}`, insights))
		end
		table.insert(rows, ui.list_group({ key = "punches", title = long_date(day), title_end = count }, items))
	end
	if not insights then
		table.insert(rows, ui.native_slot({ key = "insights", slot = "insights_hint" }))
	end
	table.insert(rows, ui.updated_line({ key = "updated", updated_at = data.update_time }))
	return ui.lazy_list({ gap = "md" }, rows)
end

--- Another day's punches come through their own watch; until they do, nothing else's are shown.
local function waiting(day: number, view: PageView<any>?): UiNode
	local failed = view and view.status == "failed"
	return ui.empty_state({
		icon = if failed then "cloud-off" else "hourglass",
		title = if failed then "Couldn't get these punches" else "Getting this day's punches",
		message = if failed then (view :: any).message else long_date(day),
		below = ui.button({ label = "Try again", icon = "refresh-cw", style = "tonal", on_press = "retry" }),
	})
end

local function day_args(day: number): { Kv }
	return { { key = "date", value = vtop_date(day) } }
end

local function watch(day: number): Effect
	return { type = "watch_page", page = "biometric", args = day_args(day) }
end

local function unwatch(day: number): Effect
	return { type = "unwatch_page", page = "biometric", args = day_args(day) }
end

local function refresh(day: number): Effect
	return { type = "refresh_page", page = "biometric", args = day_args(day) }
end

return screen({
	id = "biometric",
	title = "Biometric",
	icon = "fingerprint-pattern",
	group = "campus",
	pages = { "biometric" },

	init = function(_ctx: ScreenCtx): State
		return {}
	end,

	update = function(state: State, event: UiEvent, ctx: ScreenCtx): (State, { Effect }?)
		local shown = state.day or ctx.today
		local picked: number? = nil
		local by = "chip"
		if event.type == "number" and event.action.name == "pick" then
			picked, by = math.floor(event.value), "calendar"
		elseif event.type == "action" and event.action.name == "day" then
			picked = tonumber(event.action.arg)
		elseif event.type == "action" and event.action.name == "retry" then
			log.info("retry", { ago = ctx.today - shown })
			return state, { refresh(shown) }
		end
		if not picked or picked < FIRST_DAY or picked > ctx.today + 1 or picked == shown then
			return state, nil
		end
		log.info("day", { ago = ctx.today - picked, by = by })
		local effects: { Effect } = { { type = "haptic", style = "tick" } }
		-- Today's punches are followed by the screen's own page.
		if shown ~= ctx.today then
			table.insert(effects, unwatch(shown))
		end
		if picked ~= ctx.today then
			table.insert(effects, watch(picked))
		end
		return { day = if picked == ctx.today then nil else picked }, effects
	end,

	view = function(state: State, ctx: ScreenCtx): UiNode
		local today = ctx.today
		local day = state.day or today
		local page = ctx.pages.biometric
		local body: UiNode | false = false
		if page and page.status == "ready" and (page.data :: Data).requested_date == vtop_date(day) then
			body = day_view(page.data, day, today, ctx.insights)
		elseif day ~= today then
			body = waiting(day, page)
		end
		-- The day stays above the page while it loads or fails, so another can be picked.
		return ui.column({ gap = "none" }, {
			day_picker(day, today),
			ui.page({ page = "biometric", pull_to_refresh = true, grow = true }, { body }),
		})
	end,
})
