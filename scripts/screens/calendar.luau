--!strict
-- Academic calendar: a month of days coloured by what they are, the events of that month, and what a
-- tapped day holds. Design: `features/calendar`. The rules are those of `vtop-analytics/calendar.rs`.

type RawEntry = { date: string, kind: string, group: string, note: string }
type Data = { entries: { RawEntry }, semester_id: string, update_time: number }

--- What a day is. The first in `RANK` wins when VTOP lists several.
type Mark = "exam" | "lab_fat" | "holiday" | "no_classes" | "special" | "classes"
type Entry = { mark: Mark, title: string, label: string }
type Part = { first: number, last: number, mark: Mark, title: string }
--- A day, or a run of days with one reason or all off.
type Event = { first: number, last: number, mark: Mark, title: string, parts: { Part } }
type Calendar = {
	entries: { [number]: { Entry } },
	--- Every listed day, in order.
	days: { number },
	class_days: { [number]: boolean },
}

type State = {
	--- The semester the rest is about: another one starts over, on this month.
	semester: string?,
	--- The month shown, by its first day; nil for the one today is in.
	month: number?,
	--- The day tapped.
	day: number?,
}

local RANK: { [Mark]: number } = { exam = 1, lab_fat = 2, holiday = 3, no_classes = 4, special = 5, classes = 6 }
-- A plain class day has no colour, so the other days stand out.
local TONES: { [Mark]: Tone } = {
	exam = "danger",
	lab_fat = "warning",
	holiday = "success",
	no_classes = "neutral",
	special = "accent",
}
local LABELS: { [Mark]: string } = {
	exam = "Exam",
	lab_fat = "Lab FAT",
	holiday = "Holiday",
	no_classes = "No classes",
	special = "Event",
	classes = "Classes",
}
local ICONS: { [Mark]: Icon } = {
	exam = "pen-line",
	lab_fat = "flask-conical",
	holiday = "party-popper",
	no_classes = "calendar-off",
	special = "sparkles",
	classes = "calendar-check",
}
local LEGEND: { Mark } = { "holiday", "exam", "lab_fat", "no_classes", "special" }

local WEEKDAYS = { "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun" }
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

--- A semester is never this long: a wrong year on VTOP must not make a page for every month to it.
local MAX_MONTHS = 24
-- The engine refuses a tree over 1,500 nodes. At most: the screen without its events, with a page for
-- each month and a full day open, an event, and each part of one.
local MAX_NODES = 1500
local FRAME_NODES = 120
local EVENT_NODES = 8
local PART_NODES = 4

local function data_of(ctx: ScreenCtx): Data?
	local page = ctx.pages.academic_calendar
	return if page and page.status == "ready" then page.data else nil
end

local function settled(state: State, ctx: ScreenCtx): State
	return if state.semester == ctx.semester then state else { semester = ctx.semester }
end

-- Dates and words -------------------------------------------------------------------------------

local function month_start(day: number): number
	local year, month = time.civil_date(day)
	return time.day_number(1, month, year)
end

local function month_name(first: number): string
	local _, month = time.civil_date(first)
	return MONTHS[month]
end

--- "Thu 1 Oct".
local function date_label(day: number): string
	local _, month, date = time.civil_date(day)
	return `{WEEKDAYS[time.weekday(day)]} {date} {MONTHS[month]:sub(1, 3)}`
end

--- "Thu 1", for a day whose month is plain.
local function short_label(day: number): string
	local _, _, date = time.civil_date(day)
	return `{WEEKDAYS[time.weekday(day)]} {date}`
end

local function range_label(first: number, last: number): string
	local from = if month_start(first) == month_start(last) then short_label(first) else date_label(first)
	return `{from} – {date_label(last)}`
end

local function away(day: number, today: number): string
	local days = day - today
	if days == 0 then
		return "Today"
	elseif days == 1 then
		return "Tomorrow"
	elseif days > 0 then
		return `In {days} days`
	end
	return if days == -1 then "1 day ago" else `{-days} days ago`
end

-- What each day is ------------------------------------------------------------------------------

local EXAM_WORDS = { cat = true, fat = true, exam = true, exams = true, assessment = true, test = true }
local ROMAN = { "I", "II", "III", "IV" }

local function is_exam(kind: string, note: string): boolean
	for word in kind:gmatch("%w+") do
		if EXAM_WORDS[word] then
			return true
		end
	end
	return kind:sub(1, 3) == "cat" or note:find("exam", 1, true) ~= nil
end

--- "CAT - II" and "CAT2" read "CAT-II", "Final Assessment Test" reads "FAT".
local function exam_name(raw: string): string
	local lower = raw:lower()
	if lower == "final assessment test" or lower == "fat" then
		return "FAT"
	end
	local number = lower:match("^cat%s*%-*%s*(%w+)$")
	if number then
		local roman = ROMAN[tonumber(number) or 0]
		if roman or number:match("^[ivx]+$") then
			return "CAT-" .. (roman or number:upper())
		end
	end
	return (raw:gsub(" %- ", "-"))
end

--- Whether a note names another weekday's timetable, as "Monday Day Order".
local function other_day_order(note: string, day: number): boolean
	for word in note:gmatch("%a+") do
		for i, name in { "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday" } do
			if #word >= 3 and name:sub(1, #word) == word then
				return i ~= time.weekday(day)
			end
		end
	end
	return false
end

local function classify(raw: RawEntry, day: number): Entry
	local kind, note = text.collapse_ws(raw.kind), text.collapse_ws(raw.note)
	local lower, note_lower = kind:lower(), note:lower()
	local plain = note == "" or note_lower == "workingday" or note_lower == "working day"
	local mark: Mark, title = "special", if note == "" then kind else note
	if lower == "instructional day" then
		if note_lower:find("lab fat", 1, true) then
			mark, title = "lab_fat", "Lab FAT"
		elseif time.weekday(day) == 7 or other_day_order(note_lower, day) then
			title = if plain then "Working day" else note
		elseif plain then
			mark, title = "classes", kind
		end
	elseif lower == "holiday" then
		mark, title = "holiday", if note == "" then "Holiday" else note
	elseif lower:sub(1, 16) == "no instructional" then
		mark = "no_classes"
		title = if note == "" or note_lower == "no instructional day" then "No instructional day" else note
	elseif is_exam(lower, note_lower) then
		mark, title = "exam", exam_name(kind)
	end
	return {
		mark = mark,
		title = title,
		label = if note == "" or note_lower == lower then kind else `{kind} ({note})`,
	}
end

--- The combined view also lists other class groups' days, so "General" ones go first when there are any.
local function read(data: Data): Calendar
	local general = false
	for _, raw in data.entries do
		general = general or raw.group:lower():sub(1, 7) == "general"
	end
	local calendar: Calendar = { entries = {}, days = {}, class_days = {} }
	for _, raw in data.entries do
		local day = time.parse_iso(raw.date)
		if not day or (general and raw.group:lower():sub(1, 7) ~= "general") then
			continue
		end
		if not calendar.entries[day] then
			calendar.entries[day] = {}
			table.insert(calendar.days, day)
		end
		table.insert(calendar.entries[day], classify(raw, day))
		if text.collapse_ws(raw.kind):lower() == "instructional day" then
			calendar.class_days[day] = true
		end
	end
	table.sort(calendar.days)
	return calendar
end

--- The day's most notable entry.
local function entry_on(calendar: Calendar, day: number): Entry?
	local top: Entry? = nil
	for _, entry in calendar.entries[day] or {} do
		if not top or RANK[entry.mark] < RANK[top.mark] then
			top = entry
		end
	end
	return top
end

local function day_off(mark: Mark): boolean
	return mark == "holiday" or mark == "no_classes"
end

--- It has its own name, not the weekly "Holiday" Sunday or a plain "No instructional day".
local function named(title: string): boolean
	return title ~= "Holiday" and title ~= "No instructional day"
end

-- Events ----------------------------------------------------------------------------------------

--- Whether classes meet strictly between two days, so two exam blocks around a class week stay apart.
local function classes_between(calendar: Calendar, a: number, b: number): boolean
	for day = a + 1, b - 1 do
		local entry = entry_on(calendar, day)
		if entry and RANK[entry.mark] ~= 1 and not day_off(entry.mark) then
			return true
		end
	end
	return false
end

--- The notable days as rows in date order. Back-to-back days off are one row with a part for each
--- reason; runs of plain ones, the weekly Sunday and Monday, are left out.
local function events_of(calendar: Calendar): { Event }
	local rows: { Event } = {}
	for _, day in calendar.days do
		for _, entry in calendar.entries[day] do
			if entry.mark == "classes" then
				continue
			end
			local off = day_off(entry.mark)
			local joins: Event? = nil
			for i = #rows, 1, -1 do
				local row = rows[i]
				if off and day_off(row.mark) then
					joins = if day - row.last <= 1 then row else nil
					break
				elseif not off and row.mark == entry.mark and row.title == entry.title then
					joins = if classes_between(calendar, row.last, day) then nil else row
					break
				end
			end
			local part: Part = { first = day, last = day, mark = entry.mark, title = entry.title }
			if not joins then
				table.insert(
					rows,
					{ first = day, last = day, mark = entry.mark, title = entry.title, parts = { part } }
				)
				continue
			end
			joins.last = day
			local latest = joins.parts[#joins.parts]
			if latest.title == entry.title and latest.mark == entry.mark then
				latest.last = day
			else
				table.insert(joins.parts, part)
			end
		end
	end

	local events: { Event } = {}
	for _, row in rows do
		local keep = not day_off(row.mark)
		for _, part in row.parts do
			keep = keep or named(part.title)
			-- A run of days off with a holiday in it reads as a holiday.
			if part.mark == "holiday" then
				row.mark = "holiday"
			end
		end
		if #row.parts > 1 then
			row.title = `{row.last - row.first + 1} days off`
		end
		if keep then
			table.insert(events, row)
		end
	end
	return events
end

-- The month card --------------------------------------------------------------------------------

--- The first day of each month from the first listed day's to the last's.
local function months_of(calendar: Calendar): { number }
	local months: { number } = {}
	local at, last = month_start(calendar.days[1]), calendar.days[#calendar.days]
	while at <= last and #months < MAX_MONTHS do
		table.insert(months, at)
		at = month_start(at + 31)
	end
	return months
end

--- The month picked, else today's, else the end of the semester that is nearer.
local function month_at(months: { number }, picked: number?, today: number): number
	local this_month = month_start(today)
	for _, wanted in { picked or this_month, this_month } do
		local at = table.find(months, wanted)
		if at then
			return at
		end
	end
	return if today < months[1] then 1 else #months
end

local function grid(calendar: Calendar, first: number, selected: number?): UiNode
	local cells: { MonthCell } = {}
	for day = first, month_start(first + 31) - 1 do
		local entry = entry_on(calendar, day)
		if entry then
			table.insert(cells, { day = day, tone = TONES[entry.mark], label = entry.title })
		end
	end
	return ui.month_grid({
		key = tostring(first),
		first = first,
		cells = cells,
		selected = if selected and month_start(selected) == first then selected else nil,
		on_select = "day",
	})
end

--- Everything VTOP lists on the tapped day.
local function day_cards(calendar: Calendar, day: number, today: number): UiNode
	local cards: Children = {
		ui.row({ key = "date", gap = "sm", align = "center" }, {
			ui.text({ text = date_label(day), style = "title_small", emphasized = true, grow = true }),
			ui.status_chip({ label = away(day, today), tone = "accent" }),
		}),
	}
	local said: { [string]: boolean } = {}
	for _, entry in calendar.entries[day] or {} do
		if not said[entry.label] then
			said[entry.label] = true
			table.insert(
				cards,
				ui.callout({
					key = `entry.{entry.label}`,
					icon = ICONS[entry.mark],
					title = LABELS[entry.mark],
					text = entry.label,
					tone = TONES[entry.mark],
				})
			)
		end
	end
	if #cards == 1 then
		table.insert(cards, ui.text({ key = "none", text = "Not on the calendar", tone = "neutral" }))
	end
	return ui.column({ key = "selected", gap = "sm" }, cards)
end

local function month_card(calendar: Calendar, months: { number }, at: number, day: number?, today: number): UiNode
	local first = months[at]
	local year = time.civil_date(first)
	local picked = if day and month_start(day) == first then day else nil
	local function step(label: string, icon: Icon, to: number?): UiNode
		return ui.icon_button({
			icon = icon,
			label = label,
			style = "tonal",
			disabled = to == nil,
			on_press = { name = "month", arg = if to then tostring(to) else nil },
		})
	end

	local grids: Children = {}
	for _, month in months do
		table.insert(grids, grid(calendar, month, picked))
	end
	local legend: Children = {}
	for _, mark in LEGEND do
		table.insert(legend, ui.badge({ key = mark, label = LABELS[mark], tone = TONES[mark] }))
	end
	return ui.section_card({ key = "month" }, {
		ui.column({ gap = "md" }, {
			ui.row({ gap = "xs", align = "center" }, {
				ui.text({
					text = `{month_name(first)} {year}`,
					style = "headline_small",
					emphasized = true,
					max_lines = 1,
					grow = true,
				}),
				step("Previous month", "chevron-left", months[at - 1]),
				step("Next month", "chevron-right", months[at + 1]),
			}),
			ui.pager({ key = "months", selected = tostring(first), on_select = "swipe" }, grids),
			ui.reveal({ key = "day", open = picked ~= nil }, {
				if picked then day_cards(calendar, picked, today) else false,
			}),
			ui.row({ gap = "sm", wrap = true }, legend),
		}),
	})
end

-- The lists around it ---------------------------------------------------------------------------

--- Class days still to come, and the next holiday that is not a Sunday.
local function outlook(calendar: Calendar, today: number): UiNode
	local left = 0
	local holiday: number? = nil
	for _, day in calendar.days do
		if day > today and calendar.class_days[day] then
			left += 1
		end
		for _, entry in calendar.entries[day] do
			if not holiday and day >= today and entry.mark == "holiday" and time.weekday(day) ~= 7 then
				holiday = day
			end
		end
	end
	local entry = if holiday then entry_on(calendar, holiday) else nil
	return ui.row({ key = "outlook", gap = "xs" }, {
		ui.stat_tile({
			value = tostring(left),
			label = if left == 1 then "class day left" else "class days left",
			tone = "accent",
			grow = true,
		}),
		if holiday and entry
			then ui.stat_tile({
				value = date_label(holiday),
				label = if named(entry.title) then `Next holiday · {entry.title}` else "Next holiday",
				tone = "success",
				grow = true,
			})
			else false,
	})
end

local function part_row(part: Part): UiNode
	return ui.row({ key = `part.{part.first}.{part.title}`, gap = "sm", align = "center" }, {
		ui.icon({ icon = "dot", tone = TONES[part.mark] }),
		ui.text({
			text = if part.first == part.last
				then short_label(part.first)
				else `{short_label(part.first)} – {short_label(part.last)}`,
			style = "label_medium",
			tone = "neutral",
		}),
		ui.text({ text = part.title, max_lines = 2, grow = true }),
	})
end

local function event_row(event: Event, key: string, next: boolean, today: number, with_parts: boolean): UiNode
	local tone = TONES[event.mark]
	local days = event.last - event.first + 1
	local mixed = #event.parts > 1
	local _, _, date = time.civil_date(event.first)
	local range: string? = nil
	if days > 1 then
		range = range_label(event.first, event.last) .. if mixed then "" else ` · {days} days`
	end

	local below: Children = {}
	if next then
		local starts = event.first - today
		table.insert(
			below,
			ui.status_chip({
				key = "next",
				label = if starts < 0
					then "Now"
					elseif starts == 0 then "Next · today"
					else `Next · in {starts} {if starts == 1 then "day" else "days"}`,
				tone = tone,
				solid = true,
			})
		)
	end
	if mixed and with_parts then
		for _, part in event.parts do
			table.insert(below, part_row(part))
		end
	end
	return ui.group_item({
		key = key,
		title = event.title,
		supporting = range,
		-- Over already.
		disabled = event.last < today,
		lead = ui.column({ gap = "none", align = "center" }, {
			ui.text({ text = WEEKDAYS[time.weekday(event.first)], style = "label_small", tone = "neutral" }),
			ui.text({ text = tostring(date), style = "title_large", tone = tone, emphasized = true }),
		}),
		trailing = ui.badge({ label = LABELS[event.mark], tone = tone }),
		below = if #below > 0 then ui.column({ gap = "xs" }, below) else nil,
	})
end

local function month_events(calendar: Calendar, first: number, today: number, room: number): UiNode
	local after = month_start(first + 31)
	local events: { Event } = {}
	local parts = 0
	for _, event in events_of(calendar) do
		if event.last >= first and event.first < after then
			table.insert(events, event)
			parts += #event.parts
		end
	end
	if #events == 0 then
		return ui.text({
			key = "events",
			text = "Regular classes all month.",
			tone = "neutral",
			align = "center",
		})
	end
	local with_parts = EVENT_NODES * #events + PART_NODES * parts <= room
	local rows: Children = {}
	local seen: { [string]: number } = {}
	local next_shown = false
	for _, event in events do
		-- Two may start on one day, with the same title if VTOP gave them different marks.
		local key = `{event.first}.{event.mark}.{event.title}`
		seen[key] = (seen[key] or 0) + 1
		local next = not next_shown and event.last >= today
		next_shown = next_shown or next
		table.insert(
			rows,
			event_row(event, if seen[key] > 1 then `{key}.{seen[key]}` else key, next, today, with_parts)
		)
	end
	return ui.list_group({ key = "events", title = month_name(first) }, rows)
end

-- The screen ------------------------------------------------------------------------------------

local function content(calendar: Calendar, state: State, ctx: ScreenCtx): UiNode
	local today = time.ist_day_and_minute(ctx.now_ms)
	local months = months_of(calendar)
	local at = month_at(months, state.month, today)
	return ui.lazy_list({ gap = "md" }, {
		ctx.insights and outlook(calendar, today),
		month_card(calendar, months, at, state.day, today),
		month_events(calendar, months[at], today, MAX_NODES - FRAME_NODES),
		ui.updated_line({ key = "updated" }),
	})
end

return screen({
	id = "calendar",
	title = "Calendar",
	icon = "calendar-days",
	group = "academics",
	pages = { "academic_calendar" },

	init = function(ctx: ScreenCtx): State
		return { semester = ctx.semester }
	end,

	update = function(state: State, event: UiEvent, ctx: ScreenCtx): (State, { Effect }?)
		local nextState = table.clone(settled(state, ctx))
		if event.type == "number" then
			-- A second tap puts the day away.
			nextState.day = if nextState.day ~= event.value then event.value else nil
			log.info("day", { day = event.value, open = nextState.day ~= nil })
		elseif event.type == "select" then
			nextState.month = tonumber(event.id)
			log.info("month", { month = nextState.month, by = "swipe" })
		elseif event.type == "action" and event.action.name == "month" then
			nextState.month = tonumber(event.action.arg or "")
			log.info("month", { month = nextState.month, by = "tap" })
		end
		return nextState, nil
	end,

	view = function(saved: State, ctx: ScreenCtx): UiNode
		local data = data_of(ctx)
		local body: UiNode | false = false
		if data then
			local calendar = read(data)
			body = if #calendar.days == 0
				then ui.empty_state({
					icon = "calendar-x",
					title = "No calendar yet",
					message = "VTOP hasn't published this semester's calendar. Pull down to check again.",
				})
				else content(calendar, settled(saved, ctx), ctx)
		end
		-- The picker stays above the page while it loads or fails, so another semester can be picked.
		return ui.column({ gap = "none" }, {
			ui.native_slot({ slot = "semester_picker" }),
			-- The app's own name for `academic_calendar`, the only one its page scaffold knows: by the
			-- other it would show neither a skeleton nor what went wrong.
			ui.page({ page = "calendar", pull_to_refresh = true, grow = true }, { body }),
		})
	end,
})
