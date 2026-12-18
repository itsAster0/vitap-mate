--!strict
-- Attendance: a card for each course against VTOP's 75%. A tap opens the course, where "What if"
-- tries classes to attend or skip. With Insights off it shows only what VTOP says.
-- The list, planner and detail pages share the same course keys and projections.

-- `import` is untyped, so these repeat what this screen reads of `shared/attendance`.
type Filter = "all" | "theory" | "lab"
type Band = "safe" | "edge" | "low" | "debarred" | "none"
type Course = {
	key: string,
	code: string,
	name: string,
	kind: "theory" | "lab",
	faculty: string,
	attended: number,
	total: number,
	sessions_attended: number,
	sessions_held: number,
	sessions_unposted: number,
	percent: number,
	reported_percent: number?,
	safe: boolean,
	advice: string,
	band: Band,
	debarred: boolean,
	debar_line: string?,
	raw_debar_status: string,
}
type Projection = {
	percent: number,
	safe: boolean,
	attended: number,
	total: number,
	label: string,
	base_label: string,
	delta_label: string?,
}
type Summary = { attended: number, held: number, percent: number, label: string, low: number, debarred: number }
type Data = { records: { any }, semester_id: string, update_time: number }
type Attendance = {
	THRESHOLD: number,
	TONES: { [Band]: Tone },
	courses: (data: Data) -> { Course },
	project: (course: Course, attend: number, skip: number, od: number) -> Projection,
	summary: (all: { Course }) -> Summary,
	matching: (all: { Course }, filter: Filter) -> { Course },
	percent_label: (percent: number) -> string,
}
local attendance: Attendance = import("shared/attendance")
local LINE = attendance.THRESHOLD / 100

type State = {
	filter: Filter,
	tab: string, goal: number, target: number, planner: boolean, calendar: boolean?, mark: string,
	history_month: number?, marks: { [string]: string },
	--- The key of the course whose sheet is up.
	open: string?,
	--- Its "what if", in classes or lab sessions.
	attend: number,
	skip: number,
	od: number,
}

local TABS: { { id: Filter, label: string, icon: Icon } } = {
	{ id = "all", label = "All", icon = "layout-grid" },
	{ id = "theory", label = "Theory", icon = "book-open" },
	{ id = "lab", label = "Lab", icon = "flask-conical" },
}

local STANDINGS: { [Band]: string } = {
	safe = "Safe",
	edge = "On the line",
	low = `Below {attendance.THRESHOLD}%`,
	debarred = "Debarred",
	none = "No classes yet",
}

-- The engine refuses a tree over 1,500 nodes. At most: the screen without its cards but with a sheet
-- up, and a card.
local MAX_NODES = 1500
local FRAME_NODES = 380
local CARD_NODES = 21
-- The most one step of "What if" goes to.
local MAX_STEPS = 99

local function data_of(ctx: ScreenCtx): Data?
	local page = ctx.pages.attendance
	return if page and page.status == "ready" then page.data else nil
end

local function share(percent: number): number
	return math.clamp(percent / 100, 0, 1)
end

--- What a course shows. With Insights off only VTOP's own numbers and words, and no verdict on them.
type Shown = {
	name: string,
	tone: Tone,
	percent: string,
	fill: number,
	attended: number,
	held: number,
	unposted: number,
	debar_line: string?,
	--- "Attend 2", or "Can skip 3" for who asked for it in Settings.
	advice: string?,
}

local function shown_of(course: Course, ctx: ScreenCtx): Shown
	local name = if course.name ~= "" then course.name else course.code
	if not ctx.insights then
		local reported, status = course.reported_percent, course.raw_debar_status
		return {
			name = name,
			tone = if course.debarred then "danger" elseif course.total == 0 then "neutral" else "accent",
			percent = if reported then attendance.percent_label(reported) else "–",
			fill = share(reported or 0),
			attended = course.attended,
			held = course.total,
			unposted = 0,
			debar_line = if status ~= "" then status else nil,
		}
	end
	local plan = ctx.analytics["plan." .. course.key]
	local skips = ctx.settings.show_skip_advice == true
	return {
		name = name,
		tone = attendance.TONES[course.band],
		percent = if course.total == 0 then "–" else attendance.percent_label(course.percent),
		fill = share(course.percent),
		attended = course.sessions_attended,
		held = course.sessions_held,
		unposted = if plan then plan.unposted else course.sessions_unposted,
		debar_line = course.debar_line,
		advice = if not (plan and plan.semester_over) and course.total > 0 and (skips or not course.safe) then course.advice else nil,
	}
end


--- The course against the 75% line. VTOP draws no line, so it goes with Insights.
local function course_bar(shown: Shown, insights: boolean, props: { [string]: any }?): UiNode
	local bar: { [string]: any } = props or {}
	bar.key = bar.key or "bar"
	bar.value = shown.fill
	bar.tone = shown.tone
	bar.threshold = if insights then LINE else nil
	bar.label = `{shown.percent}, {shown.attended} of {shown.held} attended`
	return ui.progress_bar(bar :: any)
end

local MONTHS = { "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December" }
local SHORT_DAYS = { "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun" }

local function month_of(day: number): number
	local y, m = time.civil_date(day)
	return time.day_number(1, m, y)
end

local function month_title(first: number): string
	local y, m = time.civil_date(first)
	return `{MONTHS[m]} {y}`
end

local function date_label(day: number): string
	local _, m, d = time.civil_date(day)
	return `{d} {MONTHS[m]:sub(1, 3)}`
end

--- "Tue 15", or with `month` "Tue 15 Dec".
local function day_chip_label(day: number, month: boolean): string
	local _, m, d = time.civil_date(day)
	return `{SHORT_DAYS[time.weekday(day)]} {d}` .. (if month then ` {MONTHS[m]:sub(1, 3)}` else "")
end

local clock24h = false

local function clock(minutes: number): string
	if clock24h then return string.format("%02d:%02d", minutes // 60, minutes % 60) end
	local h = minutes // 60
	return string.format("%d:%02d %s", if h % 12 == 0 then 12 else h % 12, minutes % 60, if h < 12 then "AM" else "PM")
end

--- Cells of one size side by side whose frames meet, as the outlook under a card.
local function joined_cells(key: string, outer: number, inner: number, cells: { UiNode }, props: { [string]: any }?): UiNode
	local row: { [string]: any } = props or {}
	row.key, row.joined, row.space, row.gap = key, { outer = outer, inner = inner }, 2, "none"
	return ui.row(row :: any, cells)
end

-- The card --------------------------------------------------------------------------------------

--- A verdict at the end of the counts: "Debarred" solid with its sign, or the advice on a tint.
local function advice_pill(label: string, tone: Tone, solid: boolean): UiNode
	return ui.row({ key = "advice", align = "center", gap = "none", frame = { tone = tone, solid = solid, shape = "pill", inset = { x = 12, y = 6 } } }, {
		solid and ui.icon({ key = "icon", icon = "ban", size = 14 }),
		solid and ui.spacer({ key = "s", size = 4 }),
		ui.text({ key = "label", text = label, style = "label_large", emphasized = true, max_lines = 1 }),
	})
end

local function verdict(course: Course, shown: Shown, insights: boolean): UiNode | false
	-- VTOP's line may be that one word already.
	if course.debarred and (insights or course.raw_debar_status:lower() ~= "debarred") then
		return advice_pill("Debarred", shown.tone, true)
	end
	local advice = shown.advice
	-- "Don't skip" on a safe course is a nudge, not an alarm: only the chip goes grey.
	return if advice then advice_pill(advice, if course.band == "edge" then "quiet" else shown.tone, false) else false
end

local function debar_note(course: Course, shown: Shown): UiNode | false
	local line = shown.debar_line
	if not line then return false end
	return ui.row({ key = "debar", align = "center", space = 8, pad = { top = 12 }, frame = { tone = shown.tone, shape = "tile", inset = { x = 12, y = 9 } } }, {
		ui.icon({ key = "icon", icon = if course.debarred then "ban" else "info", tone = shown.tone }),
		ui.text({ key = "line", text = line, style = "label_large", max_lines = 2 }),
	})
end

--- What is left of the semester or till the exam, under a card: one sentence when nothing is.
local function outlook(course: Course, shown: Shown, ctx: ScreenCtx): UiNode | false
	local plan = ctx.analytics["plan." .. course.key]
	if not ctx.insights or not plan then return false end
	local exam = if type(plan["until"]) == "string" then plan["until"] else nil
	local left = plan.upcoming + plan.unposted
	local skips = ctx.settings.show_skip_advice == true
	local spare: { n: string?, what: string }? = nil
	if skips then
		spare = if type(plan.must_attend) ~= "number" then { what = `short of {attendance.THRESHOLD}%` }
			elseif not course.safe then { n = tostring(plan.must_attend), what = "needed" }
			else { n = tostring(plan.can_miss), what = "to spare" }
	end
	local best = `{math.floor(plan.best_percent)}%`
	local said: string
	if left > 0 then
		local parts = { `{plan.upcoming} {if exam then "left till " .. exam else "left"}` }
		if spare then table.insert(parts, if spare.n then `{spare.n} {spare.what}` else spare.what) end
		table.insert(parts, `{best} max`)
		said = table.concat(parts, "  ·  ")
	else
		said = if exam then "No classes before " .. exam else "No classes left this semester"
	end
	if left == 0 then
		return ui.text({
			key = "outlook", text = said, style = "label_large", tone = "neutral", align = "center", pad = { top = 12 },
			frame = { fill = "container", shape = "large", inset = { x = 4, y = 8 } },
		})
	end
	local function cell(key: string, value: string, caption: string?, share: number?, alert: boolean?): UiNode
		return ui.column({
			key = key, gap = "none", align = "center", share = share or 1,
			frame = { fill = if alert then nil else "container", tone = if alert then shown.tone else nil, inset = { x = 4, y = 8 }, center = true },
		}, {
			if alert
				then ui.text({ key = "value", text = value, style = "label_large", emphasized = true, max_lines = 1, align = "center" })
				else ui.text({ key = "value", text = value, style = "title_small", emphasized = true, weight = "bold", max_lines = 1, align = "center" }),
			caption ~= nil and ui.text({ key = "key", text = caption, style = "label_small", tone = "neutral", max_lines = 1, align = "center", nums = false }),
		})
	end
	local cells = { cell("left", tostring(plan.upcoming), if exam then "left till " .. exam else "left", 1.35) }
	if spare then
		table.insert(cells, if spare.n then cell("spare", spare.n, spare.what) else cell("spare", spare.what, nil, 1, true))
	end
	table.insert(cells, cell("max", best, "max"))
	return joined_cells("outlook", 16, 6, cells, { label = said, pad = { top = 12 } })
end

local function course_card(course: Course, ctx: ScreenCtx): UiNode
	local insights = ctx.insights
	local shown = shown_of(course, ctx)
	local pending = ctx.analytics["od." .. course.key]
	local rest = (if insights and course.kind == "lab" then " sessions" else "")
		.. if shown.unposted > 0 then ` · {shown.unposted} not posted` else ""

	return ui.column({
		key = course.key,
		gap = "none",
		frame = { fill = "card", shape = "extra_large_increased", inset = 16, on_press = { name = "open", arg = course.key }, label = shown.name },
	}, {
		ui.row({ key = "head", space = 12, align = "center" }, {
			ui.badge({ key = "badge", status = true, label = shown.percent, tone = shown.tone, solid = course.debarred }),
			ui.column({ key = "words", space = 4, grow = true }, {
				ui.text({ key = "name", text = shown.name, style = "title_medium", weight = "semi_bold", max_lines = 2, nums = false }),
				ui.row({ key = "kind", space = 8, align = "center" }, {
					ui.kind_chip({ key = "chip", course = course.kind }),
					ui.text({ key = "code", text = course.code, style = "label_medium", tone = "neutral", max_lines = 1, nums = false }),
				}),
				if pending
					then ui.text({ key = "od", text = `{pending.count} OD pending · {pending.label}% with OD`, style = "label_medium", weight = "semi_bold", tone = shown.tone, deep = true, max_lines = 1 })
					else false,
			}),
		}),
		course_bar(shown, insights, { height = 8, pad = { top = 12, bottom = 8 } }),
		ui.row({ key = "counts", align = "center", gap = "none" }, {
			if course.total == 0
				then ui.text({ key = "none", text = if shown.unposted > 0 then `{shown.unposted} not posted` else "No classes yet", style = "body_medium", tone = "neutral", grow = true })
				else ui.row({ key = "count", gap = "none", grow = true }, {
					ui.text({ key = "attended", text = tostring(shown.attended), style = "body_medium", weight = "bold", roll = true }),
					ui.text({ key = "held", text = `/{shown.held}`, style = "body_medium", tone = "neutral", roll = true }),
					rest ~= "" and ui.text({ key = "rest", text = rest, style = "body_medium", tone = "neutral", max_lines = 1 }),
				}),
			verdict(course, shown, insights),
		}),
		debar_note(course, shown),
		outlook(course, shown, ctx),
	})
end

-- The course sheet ------------------------------------------------------------------------------

--- A big percent with its "%" smaller: `size` for the figure, `small` for the sign, `line` its height.
local function figure(key: string, label: string, sign: boolean, size: number, line: number, small: number, tracking: number, small_tracking: number): UiNode
	local runs: { TextRun } = { { text = (label:gsub("%%$", "")) } }
	if sign then table.insert(runs, { text = "%", size = small, weight = "bold", tracking = small_tracking }) end
	return ui.text({
		key = key, runs = runs, style = "display_large", emphasized = true, size = size,
		leading = line / size, tracking = tracking, max_lines = 1,
	})
end

--- Figures on the card colour, side by side.
local function stat_tiles(stats: { Kv }): UiNode
	local tiles: { UiNode } = {}
	for i, stat in stats do
		table.insert(tiles, ui.column({ key = tostring(i), gap = "none", grow = true, frame = { fill = "card", inset = { x = 12, y = 10 } } }, {
			ui.text({ key = "value", text = stat.value, style = "headline_small", emphasized = true, size = 24, weight = "extra_bold", max_lines = 1 }),
			ui.text({ key = "label", text = stat.key, style = "label_medium", tone = "neutral", max_lines = 1, nums = false }),
		}))
	end
	return joined_cells("stats", 22, 8, tiles)
end

local function course_hero(course: Course, shown: Shown, ctx: ScreenCtx, over: boolean): UiNode
	local insights = ctx.insights
	local who = if course.faculty ~= "" then `{course.code} · {course.faculty}` else course.code
	local pending = ctx.analytics["od." .. course.key]
	local stats: { Kv } = { { key = "Attended", value = tostring(shown.attended) } }
	if insights then table.insert(stats, { key = "Missed", value = tostring(shown.held - shown.attended) }) end
	table.insert(stats, { key = if not insights then "Total" elseif course.kind == "lab" then "Sessions" else "Classes", value = tostring(shown.held) })
	local line = if insights then shown.debar_line or (if over then nil else shown.advice) else shown.debar_line
	return ui.column({ key = "hero", gap = "none", frame = { tone = shown.tone, shape = "dialog", inset = { start = 6, ["end"] = 6, top = 18, bottom = 12 } } }, {
		ui.column({ key = "top", gap = "none", pad = { x = 12 } }, {
			ui.row({ key = "who", align = "center", gap = "none" }, {
				ui.text({ key = "who", text = who, style = "label_large", weight = "semi_bold", alpha = 0.85, max_lines = 1, grow = true, nums = false }),
				ui.spacer({ key = "s", size = 8 }),
				ui.kind_chip({ key = "chip", course = course.kind, fill = "card" }),
			}),
			ui.row({ key = "figure", align = "end", gap = "none", pad = { top = 6 } }, {
				figure("percent", shown.percent, shown.percent ~= "–", 76, 72, 36, -4, -0.7),
				ui.column({ key = "verdict", gap = "none", align = "end", grow = true, pad = { start = 12, bottom = 8 } }, {
					line ~= nil and ui.text({ key = "line", text = line, style = "title_small", emphasized = true, weight = "bold", align = "end" }),
					insights and ui.text({ key = "standing", text = STANDINGS[course.band], style = "label_medium", alpha = 0.8, align = "end", nums = false }),
				}),
			}),
			if pending
				then ui.text({ key = "od", text = `{pending.count} OD pending · {pending.label}% with OD`, style = "title_small", emphasized = true, weight = "bold", pad = { top = 4 } })
				else false,
			course_bar(shown, insights, {
				height = 14, veil = true, threshold_label = if insights then `{attendance.THRESHOLD}%` else nil, pad = { top = 18, bottom = 16 },
			}),
		}),
		stat_tiles(stats),
	})
end

local STATUS: { [string]: { label: string, tone: Tone, icon: Icon, rank: number } } = {
	Absent = { label = "Absent", tone = "danger", icon = "x", rank = 4 },
	OnDuty = { label = "On duty", tone = "accent", icon = "badge-check", rank = 3 },
	Present = { label = "Present", tone = "success", icon = "check", rank = 2 },
	Other = { label = "Marked", tone = "quiet", icon = "circle-dot", rank = 1 },
}
local UNPOSTED = { label = "Not posted", tone = "quiet" :: Tone, icon = "clock" :: Icon, rank = 0 }

local function card(key: string, children: { UiNode | false }, props: { [string]: any }?): UiNode
	local column: { [string]: any } = props or {}
	column.key, column.gap = key, column.gap or "none"
	column.frame = { fill = "card", shape = "extra_large_increased", inset = 16 }
	return ui.column(column :: any, children)
end

--- Present, on duty and absent as one bar, their counts, and the run of classes attended.
local function insights_card(detail: any): UiNode
	local parts: { UiNode } = {}
	for _, part in { { detail.present, "success" }, { detail.on_duty, "accent" }, { detail.absent, "danger" } } :: { { any } } do
		if part[1] > 0 then
			table.insert(parts, ui.spacer({ key = part[2], size = 0, share = part[1], frame = { tone = part[2], solid = true, height = 18 } }))
		end
	end
	local streak = detail.streak
	local lead = if streak >= 3 then `{streak} in a row` else nil
	local rest = if type(detail.last_missed) == "number" then "last missed " .. date_label(detail.last_missed) else "never missed"
	local function count(n: number, word: string, tone: Tone): { TextRun }
		return { { text = tostring(n), weight = "bold", tone = tone, deep = true }, { text = ` {word}` } }
	end
	local left = count(detail.present, "present", "success")
	table.insert(left, { text = "  ·  " })
	for _, run in count(detail.on_duty, "on duty", "accent") do table.insert(left, run) end
	return card("insights", {
		joined_cells("bar", 9, 4, parts, { space = 3 }),
		ui.row({ key = "counts", gap = "none", pad = { top = 12 } }, {
			ui.text({ key = "left", runs = left, style = "body_medium", tone = "neutral", grow = true }),
			ui.text({ key = "right", runs = count(detail.absent, "absent", "danger"), style = "body_medium", tone = "neutral" }),
		}),
		ui.divider({ key = "rule", pad = { top = 12 } }),
		ui.row({ key = "streak", align = "center", gap = "none", pad = { top = 12 } }, {
			ui.icon({ key = "icon", icon = "flame", tone = "success" }),
			ui.spacer({ key = "s", size = 8 }),
			lead ~= nil and ui.text({ key = "lead", text = lead, style = "body_small", weight = "bold" }),
			ui.text({
				key = "rest", style = "body_small", tone = "neutral",
				text = if lead then " · " .. rest else rest:sub(1, 1):upper() .. rest:sub(2),
			}),
		}),
	})
end

--- A dot and its word under a calendar.
local function legend(items: { { label: string, tone: Tone } }): UiNode
	local dots: { UiNode } = {}
	for _, item in items do
		table.insert(dots, ui.row({ key = item.label, align = "center", gap = "none" }, {
			ui.spacer({ key = "dot", size = 0, frame = { tone = item.tone, solid = true, shape = "pill", width = 10, height = 10 } }),
			ui.text({ key = "label", text = item.label, style = "label_small", tone = "neutral", nums = false, pad = { start = 5 } }),
		}))
	end
	return ui.row({ key = "legend", wrap = true, space = 10, pad = { top = 12 } }, dots)
end

--- The month's arrows, joined; one without a month to go to is off.
local function month_arrows(months: { number }, index: number, action: string): UiNode
	local function arrow(dir: number): UiNode
		local month = months[index + dir]
		return ui.icon({
			key = if dir < 0 then "previous" else "next",
			icon = if dir < 0 then "chevron-left" else "chevron-right",
			size = 20,
			label = if dir < 0 then "Previous month" else "Next month",
			frame = {
				fill = if month then "tonal" else "faded", width = 44, height = 40, center = true,
				on_press = if month then { name = action .. "_month", arg = tostring(month) } else nil,
			},
		})
	end
	return joined_cells("arrows", 20, 8, { arrow(-1), arrow(1) })
end

--- The months a course had classes in, one at a time, each day toned by how it went.
local function history_calendar(detail: any, course: Course, state: State, ctx: ScreenCtx, marked: (any) -> boolean): UiNode | false
	type DayInfo = { statuses: { string? }, absent: number, od: number }
	local days: { [number]: DayInfo } = {}
	local months: { number } = {}
	for _, c in detail.classes do
		local info = days[c.day]
		if not info then
			info = { statuses = {}, absent = 0, od = 0 }
			days[c.day] = info
			local month = month_of(c.day)
			if not table.find(months, month) then table.insert(months, month) end
		end
		table.insert(info.statuses, c.status)
		if c.status == "Absent" then
			info.absent += 1
			if marked(c) then info.od += 1 end
		end
	end
	if #months == 0 then return false end
	table.sort(months)
	local index = (state.history_month and table.find(months, state.history_month)) or #months
	local first = months[index]
	local cells: { DayCell } = {}
	local count, absent = 0, 0
	for day, info in days do
		local function rank(s: string?): number return if s then (STATUS[s] or UNPOSTED).rank else 0 end
		table.sort(info.statuses, function(a, b) return rank(a) > rank(b) end)
		local top = info.statuses[1]
		local look = if top then STATUS[top] or UNPOSTED else UNPOSTED
		local all_od = info.od > 0 and info.od == info.absent
		local marks: { Tone } = {}
		if #info.statuses > 1 and info.od == 0 then
			for _, s in info.statuses do table.insert(marks, (if s then STATUS[s] or UNPOSTED else UNPOSTED).tone) end
		end
		local can = ctx.insights and info.absent > 0
		local _, m, d = time.civil_date(day)
		table.insert(cells, {
			day = day,
			tone = if all_od then "accent" elseif top then look.tone else "quiet",
			marks = marks,
			badge = if info.od > 0 then "OD" else nil,
			label = if can then `{d} {MONTHS[m]:sub(1, 3)}, absent` .. (if info.od > 0 then ", OD pending" else "") else nil,
			on_press = if can then { name = "od_day", arg = tostring(day) } else nil,
		})
		if month_of(day) == first then
			count += #info.statuses
			for _, s in info.statuses do if s == "Absent" then absent += 1 end end
		end
	end
	local tally: { TextRun } = { { text = tostring(count), weight = "semi_bold" }, { text = if count == 1 then " class" else " classes" } }
	if absent > 0 then
		table.insert(tally, { text = " · " })
		table.insert(tally, { text = `{absent} absent`, tone = "danger", weight = "semi_bold" })
	end
	return card("calendar", {
		ui.row({ key = "head", align = "center", gap = "none" }, {
			ui.column({ key = "title", gap = "none", grow = true }, {
				ui.text({ key = "month", text = month_title(first), style = "title_medium", emphasized = true, nums = false }),
				ctx.insights and ui.text({ key = "tally", runs = tally, style = "body_small", tone = "neutral" }),
			}),
			month_arrows(months, index, "od_day"),
		}),
		ui.day_grid({ key = "grid", first = first, cells = cells }),
		legend({ { label = "Present", tone = "success" }, { label = "On duty", tone = "accent" }, { label = "Absent", tone = "danger" }, { label = "Not posted", tone = "quiet" } }),
		ctx.insights and detail.absent > 0 and ui.text({
			key = "hint", text = "Tap an absent day or class to mark OD pending", style = "body_small", tone = "neutral", nums = false, pad = { top = 8 },
		}),
	})
end

--- A month of classes, one joined row each with its date, time and how it went.
local function history_months(rows: Children, detail: any, course: Course, ctx: ScreenCtx, marked: (any) -> boolean)
	if #detail.classes == 0 then
		table.insert(rows, ui.text({ key = "history", text = "None posted yet", tone = "neutral" }))
		return
	end
	type Month = { first: number, rows: { UiNode }, posted: number, present: number }
	local months: { Month } = {}
	for i, c in detail.classes do
		local first = month_of(c.day)
		local month = months[#months]
		if not month or month.first ~= first then
			month = { first = first, rows = {}, posted = 0, present = 0 }
			table.insert(months, month)
		end
		if c.status and c.status ~= "Other" then month.posted += 1 end
		if c.status == "Present" or c.status == "OnDuty" then month.present += 1 end
		local od = marked(c)
		local look = if od then { label = "OD pending", tone = "accent" :: Tone, icon = "clock" :: Icon } else (if c.status then STATUS[c.status] or UNPOSTED else UNPOSTED)
		local tint = c.status == "Absent" or c.status == "OnDuty"
		local can = ctx.insights and c.status == "Absent"
		local times = if type(c.start) == "number"
			then clock(c.start):gsub(" ", "\u{00A0}") .. (if type(c["end"]) == "number" then "–\u{200B}" .. clock(c["end"]):gsub(" ", "\u{00A0}") else "")
			else nil
		local parts: { string } = {}
		if c.slot ~= "" then table.insert(parts, c.slot) end
		if times then table.insert(parts, times) end
		local _, _, d = time.civil_date(c.day)
		table.insert(month.rows, ui.row({
			key = tostring(i),
			align = "center",
			gap = "none",
			frame = {
				fill = "card", inset = { start = 10, ["end"] = 12, top = 10, bottom = 10 },
				on_press = if can then { name = "od_class", arg = `{c.day},{i}` } else nil,
				label = if can then (if od then "Unmark OD pending" else "Mark OD pending") else nil,
			},
		}, {
			ui.column({
				key = "date", gap = "none", align = "center",
				frame = { tone = if tint then look.tone else nil, fill = if tint then nil else "container", shape = "tile", width = 44, height = 44, center = true },
			}, {
				ui.text({ key = "d", text = tostring(d), style = "title_small", emphasized = true, weight = "extra_bold", leading = 18 / 14 }),
				ui.text({ key = "w", text = SHORT_DAYS[time.weekday(c.day)], style = "label_small", weight = "semi_bold", alpha = 0.8, nums = false }),
			}),
			ui.spacer({ key = "s", size = 10 }),
			ui.column({ key = "words", gap = "none", grow = true }, {
				ui.text({ key = "time", text = table.concat(parts, " · "), style = "body_medium", emphasized = true, max_lines = 3 }),
				type(c.remark) == "string" and c.remark ~= "" and ui.text({ key = "remark", text = c.remark, style = "body_small", tone = "neutral", nums = false }),
			}),
			ui.spacer({ key = "s2", size = 8 }),
			ui.badge({ key = "status", label = look.label, tone = look.tone, icon = look.icon, chip = true }),
		}))
	end
	for _, month in months do
		table.insert(rows, ui.column({ key = `history.{month.first}`, gap = "none" }, {
			ui.row({ key = "head", align = "center", gap = "none", pad = { start = 8, ["end"] = 8, bottom = 8 } }, {
				ui.text({ key = "month", text = month_title(month.first), style = "title_medium", emphasized = true, grow = true, nums = false }),
				ctx.insights and ui.text({ key = "count", text = `{month.present}/{month.posted}`, style = "label_large", weight = "semi_bold", tone = "neutral" }),
			}),
			ui.column({ key = "rows", gap = "none", space = 2, joined = { outer = 22, inner = 6 } }, month.rows),
		}))
	end
end

-- The calculator --------------------------------------------------------------------------------

local function planned(days: { any }, marks: { [string]: string }): (number, number)
	local attend, skip = 0, 0
	for _, d in days do
		local mark = marks[tostring(d.day)]
		if mark == "skip" then skip += d.classes elseif mark == "attend" then attend += d.classes end
	end
	return attend, skip
end

--- The class days of `days`, a month at a time, each pickable; `square` days for the planner.
local function plan_months(days: { any }, marks: { [string]: string }, action: string, square: boolean): UiNode
	local months: { number } = {}
	local cells: { [number]: { DayCell } } = {}
	local seen: { [number]: boolean } = {}
	for _, d in days do
		if seen[d.day] then continue end
		seen[d.day] = true
		local first = month_of(d.day)
		if not cells[first] then
			cells[first] = {}
			table.insert(months, first)
		end
		local mark = marks[tostring(d.day)]
		local n = d.classes or 1
		table.insert(cells[first], {
			day = d.day,
			tone = if mark == "skip" then "danger" elseif mark == "attend" then "success" else nil,
			corner = if not square and n > 1 then `×{n}` else nil,
			icon = if square and mark then (if mark == "skip" then "x" else "check") else nil,
			label = day_chip_label(d.day, true),
			on_press = { name = action, arg = tostring(d.day) },
		})
	end
	local grids: { UiNode } = {}
	for _, first in months do
		local _, m = time.civil_date(first)
		table.insert(grids, ui.column({ key = tostring(first), space = 4 }, {
			ui.text({ key = "month", text = MONTHS[m], style = "label_large", tone = "neutral", nums = false }),
			ui.day_grid({ key = "grid", first = first, cells = cells[first], pick = true, square = square }),
		}))
	end
	return ui.column({ key = "months", space = 12 }, grids)
end

--- Days to attend or miss, as chips for the next week or the whole calendar.
local function mark_days(days: { any }, state: State, going: number, missing: number): { UiNode | false }
	local first = days[1].day
	local said: { string } = {}
	if going > 0 then table.insert(said, `attending {going}`) end
	if missing > 0 then table.insert(said, `missing {missing}`) end
	local title = table.concat(said, ", ")
	title = if title == "" then "Days you'll attend or miss" else title:sub(1, 1):upper() .. title:sub(2)
	local function chip(d: any, month: boolean): UiNode
		local key = tostring(d.day)
		local mark = state.marks[key]
		return ui.choice_chip({
			key = key, label = day_chip_label(d.day, month) .. (if (d.classes or 1) > 1 then ` ×{d.classes}` else ""),
			selected = mark ~= nil, icon = if mark == "skip" then "x" elseif mark then "check" else nil,
			on_press = { name = "plan_day", arg = key },
		})
	end
	local out: { UiNode | false } = {
		ui.row({ key = "days.head", align = "center", gap = "none", pad = { top = 10, bottom = 8 } }, {
			ui.column({ key = "words", gap = "none", grow = true }, {
				ui.text({ key = "title", text = title, style = "title_small", nums = false }),
				ui.text({ key = "hint", text = (if state.calendar then "Every class day" else "Next 7 days") .. " · tap to attend, again to miss", style = "body_small", tone = "neutral", nums = false }),
			}),
			ui.icon_button({ key = "calendar", icon = if state.calendar then "chevron-up" else "calendar-days", label = if state.calendar then "Week" else "Calendar", style = "tonal", on_press = "calendar" }),
		}),
	}
	if state.calendar then
		table.insert(out, plan_months(days, state.marks, "plan_day", false))
		return out
	end
	local week: { UiNode } = {}
	local later: { any } = {}
	for _, d in days do
		if d.day < first + 7 then table.insert(week, chip(d, false))
		elseif state.marks[tostring(d.day)] then table.insert(later, d) end
	end
	table.insert(out, ui.row({ key = "week", scrolls = true, space = 6 }, week))
	if #later > 0 then
		local chips: { UiNode } = { ui.text({ key = "label", text = "Also marked later:", style = "body_small", tone = "neutral", nums = false }) }
		for _, d in later do table.insert(chips, chip(d, true)) end
		table.insert(out, ui.row({ key = "later", wrap = true, space = 6, align = "center", pad = { top = 8 } }, chips))
	end
	return out
end

local function what_if(course: Course, state: State, days: { any }, ctx: ScreenCtx): UiNode
	local going, missing = planned(days, state.marks)
	local attended, held = course.sessions_attended, course.sessions_held
	local absences = math.max(0, held - attended)
	-- Fewer may be absent than when it was set, if VTOP posted some since.
	local od = math.min(state.od, absences)
	local pending = ctx.analytics["od." .. course.key]
	local pending_count = if pending then pending.count else 0
	local changed = state.attend + going > 0 or state.skip + missing > 0 or od ~= pending_count
	local result = attendance.project(course, state.attend + going, state.skip + missing, od)
	local tone: Tone = if result.safe then "success" else "danger"
	local unit = if course.kind == "lab" then "sessions" else "classes"
	local basis = `Using {attended} of {held} {unit}`
		.. (if course.sessions_unposted > 0 then ` · {course.sessions_unposted} not posted` else "")
		.. (if pending_count > 0 then ` · {pending_count} OD pending` else "")
	local steps: { UiNode | false } = {
		ui.stepper({ key = "attend", label = "Attend", value = state.attend, min = 0, max = MAX_STEPS, on_change = "attend", pad = { y = 8 } }),
		ui.divider({ key = "d1", faint = true }),
		ui.stepper({ key = "skip", label = "Skip", value = state.skip, min = 0, max = MAX_STEPS, on_change = "skip", pad = { y = 8 } }),
		-- On duty but marked absent so far: VTOP turns them present once the OD is in.
		absences > 0 and ui.divider({ key = "d2", faint = true }),
		absences > 0 and ui.stepper({ key = "od", label = "OD pending", value = od, min = 0, max = absences, on_change = "od", pad = { y = 8 } }),
		#days > 0 and ui.divider({ key = "d3", faint = true }),
	}
	if #days > 0 then
		for _, node in mark_days(days, state, going, missing) do table.insert(steps, node) end
	end
	return ui.column({ key = "whatif", gap = "none", frame = { fill = if changed then nil else "card", tone = if changed then tone else nil, shape = "dialog", inset = 6 } }, {
		ui.column({ key = "top", gap = "none", pad = { start = 12, ["end"] = 12, top = 4, bottom = 16 } }, {
			ui.row({ key = "head", align = "center", gap = "none" }, {
				ui.text({ key = "title", text = "What if", style = "title_medium", emphasized = true, grow = true, nums = false }),
				-- Always there, so the card does not jump when it turns on.
				ui.button({ key = "reset", label = "Reset", style = "ghost", disabled = not changed, on_press = "reset" }),
			}),
			ui.text({ key = "basis", text = basis, style = "label_large", alpha = 0.85 }),
			ui.row({ key = "figure", align = "end", gap = "none", pad = { top = 6 } }, {
				figure("percent", result.label .. "%", true, 64, 62, 30, -3.5, -0.6),
				result.delta_label ~= nil and ui.text({
					key = "delta", text = result.delta_label, style = "label_large", emphasized = true, weight = "extra_bold",
					pad = { start = 12, bottom = 8 }, frame = { tone = tone, solid = true, shape = "pill", inset = { x = 10, y = 3 } },
				}),
				ui.spacer({ key = "s", size = 0, grow = true }),
				changed and ui.text({ key = "of", text = `{result.attended} of {result.total}`, style = "title_small", emphasized = true, pad = { bottom = 8 } }),
			}),
			ui.progress_bar({
				key = "bar", value = share(result.percent), tone = tone, threshold = LINE, marker = if changed then share(course.percent) else nil,
				height = 14, veil = true, pad = { top = 16 }, label = `{result.label}%, {result.attended} of {result.total}`,
			}),
		}),
		ui.column({ key = "steps", gap = "none", frame = { fill = "card", shape = "card", inset = { start = 14, ["end"] = 14, top = 6, bottom = 14 } } }, steps),
	})
end

--- Classes left as cells: those to attend filled, the rest open.
local function left_strip(left: number, must: number, tone: Tone): UiNode
	local cells: { UiNode } = {}
	-- Past about forty the cells would be slivers, so it is one bar split at what must be attended.
	if left > 38 then
		if must > 0 then table.insert(cells, ui.spacer({ key = "must", size = 0, share = must, frame = { tone = tone, solid = true, height = 22 } })) end
		if left > must then table.insert(cells, ui.spacer({ key = "rest", size = 0, share = left - must, frame = { tone = tone, border = tone, height = 22 } })) end
	else
		for i = 1, left do
			table.insert(cells, ui.spacer({
				key = tostring(i), size = 0, grow = true,
				frame = { tone = tone, solid = i <= must, border = if i <= must then nil else tone, height = 22, shape = "small" },
			}))
		end
	end
	return ui.row({ key = "strip", space = 3, gap = "none", pad = { bottom = 16 } }, cells)
end

local function goal_card(plans: { any }, state: State, course: Course): UiNode | false
	if #plans == 0 then return false end
	local target = math.clamp(state.target, 1, #plans)
	local plan = plans[target]
	local left = plan.upcoming + plan.unposted
	local need = math.max(0, math.ceil(state.goal * (plan.held + left) / 100) - plan.attended)
	local must: number? = if need <= left then need else nil
	local can_miss = if must then left - must else 0
	local tone: Tone = if must == nil then "danger" elseif can_miss == 0 then "warning" else "success"
	local choices: { ChoiceOption } = {}
	for i, p in plans do
		choices[i] = { id = tostring(i), label = if type(p["until"]) == "string" then "Till " .. p["until"] else "Semester end" }
	end
	local unit = if course.kind == "lab" then "sessions" else "classes"
	local said = { `{left} {unit} left` }
	if plan.unposted > 0 then table.insert(said, `{plan.unposted} not posted`) end
	table.insert(said, `best {math.floor(plan.best_percent)}%`)
	local function count(key: string, value: string, label: string, frame: { [string]: any }, value_tone: Tone?, label_tone: Tone?): UiNode
		return ui.column({ key = key, gap = "none", grow = true, frame = frame :: any }, {
			ui.text({ key = "value", text = value, style = "headline_large", emphasized = true, size = 34, weight = "extra_bold", leading = 36 / 34, tone = value_tone }),
			ui.text({ key = "label", text = label, style = "body_medium", weight = "medium", tone = label_tone, nums = false }),
		})
	end
	return card("plan", {
		ui.text({ key = "title", text = `To finish at {state.goal}%`, style = "title_medium", emphasized = true, nums = false, pad = { bottom = 12 } }),
		ui.connected_choice({ key = "goal", selected = tostring(state.goal), on_select = "goal", pad = { bottom = 12 }, options = {
			{ id = "75", label = "75%" }, { id = "80", label = "80%" }, { id = "85", label = "85%" }, { id = "90", label = "90%" },
		} }),
		#plans > 1 and ui.connected_choice({ key = "until", selected = tostring(target), on_select = "target", options = choices, pad = { bottom = 16 } }),
		left > 0 and left_strip(left, must or left, tone),
		joined_cells("counts", 22, 8, {
			count("must", if must then tostring(must) else "–", if must then "must attend" else `can't reach {state.goal}%`,
				{ fill = "container", inset = { x = 14, y = 12 } }, if must then nil else "danger", "neutral"),
			count("miss", tostring(can_miss), "can miss", { tone = tone, inset = { x = 14, y = 12 } }),
		}),
		ui.row({ key = "foot", align = "center", gap = "none", pad = { top = 12 } }, {
			ui.text({ key = "said", text = table.concat(said, " · "), style = "body_small", tone = "neutral", grow = true }),
			must ~= nil and left > 0 and ui.button({ key = "try", label = "Try it", style = "tonal", on_press = { name = "try", arg = `{must},{can_miss}` } }),
		}),
	})
end

-- Plan days -------------------------------------------------------------------------------------

local function unposted_note(courses: number): UiNode
	return ui.row({ key = "unposted", align = "start", gap = "none", pad = { x = 16 }, frame = { tone = "warning", shape = "medium", inset = 12 } }, {
		ui.icon({ key = "icon", icon = "info", size = 16, tone = "warning", pad = { top = 2 } }),
		ui.text({
			key = "text", style = "body_small", nums = false, grow = true, pad = { start = 8 },
			text = (if courses == 1 then "1 course has" else `{courses} courses have`)
				.. " classes VTOP hasn't posted yet. They aren't counted here, so these numbers can change once they're posted.",
		}),
	})
end

local function plan_row(c: Course, attend: number, skip: number, unposted: number, result: Projection): UiNode
	local function unit(n: number): string
		if c.kind == "lab" then return if n == 1 then " session" else " sessions" end
		return if n == 1 then " class" else " classes"
	end
	local parts = { if c.kind == "lab" then "Lab" else "Theory" }
	if attend > 0 then table.insert(parts, `attend {attend}{unit(attend)}`) end
	if skip > 0 then table.insert(parts, `miss {skip}{unit(skip)}`) end
	if unposted > 0 then table.insert(parts, `{unposted} not posted`) end
	return ui.row({ key = c.key, align = "center", gap = "none", pad = { x = 16 } }, {
		ui.column({ key = "words", gap = "none", grow = true }, {
			ui.text({ key = "name", text = if c.name ~= "" then c.name else c.code, style = "title_small", max_lines = 1, nums = false }),
			ui.text({ key = "what", text = table.concat(parts, " · "), style = "body_small", tone = "neutral", nums = false }),
		}),
		ui.text({ key = "from", text = `{result.base_label}% → `, style = "label_large", tone = "neutral" }),
		ui.text({
			key = "to", text = result.label .. "%", style = "label_large", emphasized = true,
			frame = { tone = if result.safe then "success" else "danger", shape = "small", inset = { x = 8, y = 2 } },
		}),
	})
end

local function skip_sheet(courses: { Course }, state: State, ctx: ScreenCtx): UiNode
	local days: { any } = {}
	local seen: { [number]: boolean } = {}
	local hits = {}
	local behind, plans = 0, 0
	for _, c in courses do
		local plan = ctx.analytics["plan." .. c.key]
		if not plan then continue end
		plans += 1
		for _, d in plan.days do
			if not seen[d.day] then
				seen[d.day] = true
				table.insert(days, { day = d.day, classes = 1 })
			end
		end
		local attend, skip = planned(plan.days, state.marks)
		if attend + skip > 0 then
			if plan.unposted > 0 then behind += 1 end
			table.insert(hits, { course = c, attend = attend, skip = skip, unposted = plan.unposted, result = attendance.project(c, attend, skip, 0) })
		end
	end
	table.sort(days, function(a, b) return a.day < b.day end)
	table.sort(hits, function(a, b) return a.result.percent < b.result.percent end)
	local head: { UiNode | false } = {
		ui.row({ key = "header", align = "center", gap = "none", pad = { start = 16, ["end"] = 8, top = 8 } }, {
			ui.text({ key = "title", text = "Plan days", style = "title_large", emphasized = true, grow = true, nums = false }),
			ui.button({ key = "clear", label = "Clear", style = "ghost", disabled = next(state.marks) == nil, on_press = "clear" }),
		}),
		ui.text({
			key = "hint", text = "Tap days you plan to skip or attend to see how each course is affected.",
			style = "body_medium", tone = "neutral", nums = false, pad = { x = 16, top = 4, bottom = 12 },
		}),
	}
	if #days == 0 then
		table.insert(head, ui.text({ key = "none", text = "No classes left before the next exam.", style = "body_large", nums = false, pad = 16 }))
		return ui.sheet({ key = "skip_day", tall = true, on_dismiss = "close" }, { ui.column({ key = "plan", gap = "none", grow = true }, head) })
	end
	local picker: UiNode
	if state.calendar then
		picker = plan_months(days, state.marks, "pick_day", true)
		picker = ui.column({ key = "calendar", gap = "none", pad = { x = 16 } }, { picker })
	else
		local chips: { UiNode } = {}
		for _, d in days do
			if d.day >= days[1].day + 7 then break end
			local key = tostring(d.day)
			local mark = state.marks[key]
			table.insert(chips, ui.choice_chip({
				key = key, label = day_chip_label(d.day, true), selected = mark ~= nil,
				icon = if mark == "skip" then "x" elseif mark then "check" else nil,
				on_press = { name = "pick_day", arg = key },
			}))
		end
		picker = ui.row({ key = "week", scrolls = true, space = 8, gap = "none", pad = { x = 16 } }, chips)
	end
	local rows: { UiNode | false } = {
		ui.connected_choice({ key = "mark", selected = state.mark, on_select = "mark", pad = { x = 16 }, options = {
			{ id = "skip", label = "Skip", icon = "x" }, { id = "attend", label = "Attend", icon = "check" },
		} }),
		ui.column({ key = "days", gap = "none" }, {
			ui.row({ key = "period", align = "center", gap = "none", pad = { start = 16, ["end"] = 8 } }, {
				ui.text({ key = "title", text = if state.calendar then "Every class day" else "Next 7 days", style = "title_small", grow = true, nums = false }),
				ui.button({
					key = "calendar", label = if state.calendar then "Week" else "Calendar", style = "ghost",
					icon = if state.calendar then "chevron-up" else "calendar-days", on_press = "calendar",
				}),
			}),
			picker,
		}),
	}
	if #hits == 0 then
		table.insert(rows, ui.text({ key = "prompt", text = "Tap a day above.", style = "body_medium", tone = "neutral", nums = false, pad = { x = 16 } }))
	else
		-- Held but not on VTOP yet: not counted, so the numbers can still move.
		if behind > 0 then table.insert(rows, unposted_note(behind)) end
		for _, hit in hits do table.insert(rows, plan_row(hit.course, hit.attend, hit.skip, hit.unposted, hit.result)) end
		local others = plans - #hits
		if others > 0 then
			table.insert(rows, ui.text({
				key = "others", style = "body_small", tone = "neutral", pad = { x = 16 },
				text = `{others} other {if others == 1 then "course has" else "courses have"} no class on those days`,
			}))
		end
	end
	table.insert(head, ui.lazy_list({ key = "plans", grow = true, gap = "md", pad = { bottom = 24 } }, rows))
	return ui.sheet({ key = "skip_day", tall = true, on_dismiss = "close" }, { ui.column({ key = "plan", gap = "none", grow = true }, head) })
end

-- The course ------------------------------------------------------------------------------------

local function detail_body(course: Course, state: State, ctx: ScreenCtx): UiNode
	local page = ctx.pages.attendance_detail
	local detail = if page and page.data and page.data.key == course.key then page.data else nil
	local plans = if detail then detail.plans else {}
	local days = if #plans > 0 then plans[#plans].days else {}
	local shown = shown_of(course, ctx)
	local over = false
	for _, plan in plans do if plan.semester_over then over = true end end
	-- Absences marked OD pending, only while Insights are on.
	local function marked(c: any): boolean
		if not ctx.insights or c.status ~= "Absent" then return false end
		for _, m in ctx.analytics.pending or {} do
			if m.course_key == course.key and m.day == c.day and m.slot == c.slot and m.start == c.start then return true end
		end
		return false
	end
	local rows: Children = { course_hero(course, shown, ctx, over) }
	if not ctx.insights then table.insert(rows, ui.native_slot({ key = "hint", slot = "insights_hint" })) end
	if detail then
		local posted = false
		for _, c in detail.classes do if c.status then posted = true break end end
		if ctx.insights and posted then table.insert(rows, insights_card(detail)) end
		if #detail.classes > 0 then table.insert(rows, history_calendar(detail, course, state, ctx, marked)) end
		history_months(rows, detail, course, ctx, marked)
		table.insert(rows, ui.column({ key = "updated", align = "center", pad = { y = 12 } }, { ui.updated_line({ key = "line", updated_at = detail.update_time }) }))
	elseif page and page.status == "failed" then
		table.insert(rows, ui.callout({ key = "failed", icon = "info", text = page.message or "Couldn't load history" }))
	else
		table.insert(rows, ui.text({ key = "loading", text = "Loading class history…", tone = "neutral" }))
	end
	local pad = { x = 16, top = 16, bottom = 24 }
	local overview = ui.lazy_list({ key = "overview", gap = "lg", grow = true, pad = pad }, rows)
	local pages: Children = { overview }
	if ctx.insights then
		table.insert(pages, ui.lazy_list({ key = "calculator", gap = "lg", grow = true, pad = pad }, {
			what_if(course, state, days, ctx),
			goal_card(plans, state, course),
		}))
	end
	return ui.column({ key = "detail", grow = true, gap = "none" }, {
		if not ctx.item then ui.row({ key = "title", align = "center", gap = "none", pad = { start = 24, ["end"] = 8, bottom = 4 } }, {
			ui.text({ key = "name", text = shown.name, style = "title_medium", emphasized = true, grow = true, max_lines = 2, nums = false }),
			ui.icon_button({ key = "refresh", icon = "refresh-cw", label = "Refresh", on_press = "refresh_history", disabled = page and page.refreshing }),
		}) else false,
		if ctx.insights then ui.connected_choice({ key = "detail_tab", pager = "detail", selected = state.tab, on_select = "tab", pad = { x = 16, y = 4 }, options = {
			{ id = "overview", label = "Overview", icon = "list" }, { id = "calculator", label = "Calculator", icon = "calculator" },
		} }) else false,
		if ctx.insights then ui.pager({ key = "detail", selected = state.tab, grow = true, on_select = "tab" }, pages) else overview,
	})
end

local function guide(): UiNode
	local rows: Children = {
		ui.callout({ key = "warning", icon = "triangle-alert", title = "Estimates only, not official", tone = "warning",
			text = "These figures use your saved VTOP attendance, timetable and academic calendar. Check VTOP before skipping a class." }),
		ui.section_card({ key = "example", title = "An example course", subtitle = "22/24 · 1 not posted" }, {
			ui.column({ gap = "md" }, {
				ui.badge({ label = "92%", tone = "success", status = true }),
				ui.progress_bar({ value = 22 / 24, tone = "success", threshold = LINE }),
				ui.metric_strip({ metrics = { { key = "left", value = "16" }, { key = "to spare", value = "8" }, { key = "max", value = "95%" } } }),
			}),
		}),
	}
	for i, pair in {
		{ "92%", "VTOP rounds up. A displayed 75% can still mean Attend 1 because the threshold uses the exact figure." },
		{ "22/24", "Attended out of posted classes. On duty counts as attended." },
		{ "1 not posted", "An earlier class whose attendance is still unknown counts as open." },
		{ "Can skip 5", "22 of 29 is 75.9%. Missing one more puts you at 22 of 30, or 73.3%. Attend means consecutive classes needed to reach 75%." },
		{ "16 left", "Scheduled classes before the exam or semester end, excluding holidays and exams. Today’s classes count until they start." },
		{ "8 to spare", "Of 17 open classes, attend 9 to finish at 31 of 41, or 75.6%. Needed shows how many to attend when below 75%." },
		{ "95% max", "Attending every open class gives 39 of 41, or 95.1%." },
		{ "Labs", "VTOP counts two periods per lab. The outlook counts sessions and stops at the lab FAT." },
		{ "Where it can be off", "Changed day orders, holidays, early cutoffs, cancellations, extra classes and late corrections affect estimates. Pull down to refresh." },
	} do
		table.insert(rows, ui.section_card({ key = tostring(i), title = pair[1], subtitle = pair[2] }, {}))
	end
	return ui.lazy_list({ key = "guide", gap = "md", grow = true }, rows)
end

-- The screen ------------------------------------------------------------------------------------

type Tab = { id: Filter, label: string, icon: Icon, courses: { Course } }

--- Theory and Lab only when there are both to tell apart. All alone
--- when the lists together would be too many nodes.
local function tabs_of(courses: { Course }): { Tab }
	local tabs: { Tab } = {}
	local cards = 0
	for _, tab in TABS do
		local some = attendance.matching(courses, tab.id)
		local wanted = #some > 0
		if tab.id == "theory" or tab.id == "lab" then
			wanted = wanted and #some < #courses
		end
		if wanted then
			cards += #some
			table.insert(tabs, { id = tab.id, label = `{tab.label} {#some}`, icon = tab.icon, courses = some })
		end
	end
	return if cards * CARD_NODES <= MAX_NODES - FRAME_NODES then tabs else { tabs[1] }
end

local function list(tab: Tab, ctx: ScreenCtx): UiNode
	local rows: Children = {}
	for _, course in tab.courses do
		table.insert(rows, course_card(course, ctx))
	end
	if not ctx.insights then
		table.insert(rows, ui.native_slot({ key = "insights", slot = "insights_hint" }))
	end
	table.insert(rows, ui.updated_line({ key = "updated" }))
	return ui.lazy_list({ key = tab.id, gap = "md", pad = { start = 8, top = 4, ["end"] = 8, bottom = 16 } }, rows)
end

local function course_tabs(courses: { Course }, state: State, ctx: ScreenCtx): UiNode
	local tabs = tabs_of(courses)
	local selected: Filter = "all"
	local options: { ChoiceOption } = {}
	local lists: Children = {}
	for i, tab in tabs do
		if tab.id == state.filter then
			selected = tab.id
		end
		options[i] = { id = tab.id, label = tab.label, icon = tab.icon }
		lists[i] = list(tab, ctx)
	end
	local canPlan = false
	for _, course in courses do
		local plan = ctx.analytics["plan." .. course.key]
		if ctx.insights and plan and #plan.days > 0 then canPlan = true break end
	end
	return ui.column({ gap = "none", grow = true }, {
		(#tabs > 1 or canPlan) and ui.row({ key = "filters", gap = "none", align = "center", pad = { start = 8, top = 4, ["end"] = 8, bottom = 8 } }, {
			#tabs > 1 and ui.connected_choice({
				grow = true,
				options = options,
				selected = selected,
				label_on_selected = true,
				pager = "courses",
				key = "filter", on_select = "filter",
			}),
			#tabs <= 1 and ui.spacer({ key = "s", size = 0, grow = true }),
			canPlan and ui.icon_button({ key = "skip_day.open", label = "Skip days", icon = "calendar-minus", style = "tonal", on_press = "planner", pad = { start = 8 } }),
		}),
		ui.pager({ key = "courses", selected = selected, on_select = "swipe", grow = true }, lists),
	})
end

return screen({
	id = "attendance",
	title = "Attendance",
	icon = "user-check",
	group = "academics",
	pages = { "attendance" },

	init = function(_ctx: ScreenCtx): State
		local key = _ctx.item
		local od = if key then _ctx.analytics["od." .. key] else nil
		return { filter = "all", attend = 0, skip = 0, od = if od then od.count else 0, open = key,
			tab = "overview", planner = false, mark = "skip", goal = 75, target = 1, marks = {} }
	end,

	update = function(state: State, event: UiEvent, _ctx: ScreenCtx): (State, { Effect }?)
		local nextState = table.clone(state)
		if event.type == "select" then
			local name = event.action.name
			if name == "tab" then nextState.tab = event.id
			elseif name == "mark" then nextState.mark = event.id
			elseif name == "goal" then nextState.goal = tonumber(event.id) or 75
			elseif name == "target" then nextState.target = tonumber(event.id) or 1 end
			for _, tab in TABS do
				if tab.id == event.id then
					log.info("filter", { filter = tab.id, by = if event.action.name == "swipe" then "swipe" else "tap" })
					nextState.filter = tab.id
				end
			end
		elseif event.type == "number" then
			local name, value = event.action.name, math.clamp(math.round(event.value), 0, MAX_STEPS)
			if name == "attend" then
				nextState.attend = value
			elseif name == "skip" then
				nextState.skip = value
			elseif name == "od" then
				nextState.od = value
			end
			log.info("what if", { [name] = value, course = state.open })
		elseif event.type == "action" then
			local name, arg = event.action.name, event.action.arg
			if name == "open" or name == "reset" or name == "close" or name == "planner" then
				local pending = _ctx.analytics["od." .. (arg or state.open or "")]
				nextState.attend, nextState.skip, nextState.od = 0, 0, if pending then pending.count else 0
				nextState.marks = {}
				if name ~= "reset" then
					nextState.tab, nextState.goal, nextState.target, nextState.history_month = "overview", 75, 1, nil
					nextState.planner, nextState.mark, nextState.calendar = name == "planner", "skip", false
					nextState.open = if name == "open" then arg else nil
				end
			end
			if name == "open" or name == "close" or name == "refresh_history" then
				local key = arg or state.open
				if key then
					local args = { { key = "course_key", value = key } }
					if name == "open" then return nextState, { { type = "watch_page", page = "attendance_detail", args = args } } end
					if name == "close" then return nextState, { { type = "unwatch_page", page = "attendance_detail", args = args } } end
					return nextState, { { type = "refresh_page", page = "attendance_detail", args = args } }
				end
			elseif name == "calendar" then nextState.calendar = not state.calendar
			elseif name == "od_day" and arg and _ctx.insights then
				return nextState, { { type = "toggle_pending", day = tonumber(arg) or 0 } }
			elseif name == "plan_day" and arg then
				-- In the course: attend, then miss, then neither.
				nextState.marks = table.clone(state.marks)
				local was = state.marks[arg]
				nextState.marks[arg] = if was == "attend" then "skip" elseif was == "skip" then nil else "attend"
			elseif name == "pick_day" and arg then
				nextState.marks = table.clone(state.marks)
				nextState.marks[arg] = if state.marks[arg] == state.mark then nil else state.mark
			elseif name == "clear" then nextState.marks = {}
			elseif name == "od_day_month" then nextState.history_month = tonumber(arg)
			elseif arg and (name == "try" or name == "od_class") then
				local a, b = arg:match("^(%d+),(%d+)$")
				if a and b then
					if name == "od_class" then return nextState, { { type = "toggle_pending", day = tonumber(a) or 0, index = tonumber(b) } } end
					nextState.attend, nextState.skip, nextState.od, nextState.marks = tonumber(a) or 0, tonumber(b) or 0, 0, {}
				end
			end
			log.info(event.action.name, { course = event.action.arg or state.open })
		end
		return nextState, nil
	end,

	view = function(state: State, ctx: ScreenCtx): UiNode
		clock24h = ctx.settings.clock_24h == true
		if ctx.item == "guide" then return ui.page({}, { guide() }) end
		local data = data_of(ctx)
		local body: UiNode | false = false
		local sheet: UiNode | false = false
		if data then
			local courses = attendance.courses(data)
			body = if #courses == 0
				then ui.empty_state({ icon = "clipboard-list", title = "No attendance yet" })
				else course_tabs(courses, state, ctx)
			if state.planner and ctx.insights then sheet = skip_sheet(courses, state, ctx) end
			for _, course in courses do
				if course.key == state.open then
					local content = detail_body(course, state, ctx)
					if ctx.item then body = content
					else sheet = ui.sheet({ key = "course", tall = true, on_dismiss = "close" }, { content }) end
				end
			end
		end
		return ui.page({ page = "attendance", pull_to_refresh = true }, {
			body,
			sheet,
		})
	end,
})
