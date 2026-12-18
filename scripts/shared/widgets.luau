--!strict
-- Worker-only views. All dates, preferences and data come from the caller.
local attendance = import("shared/attendance")
local timetable = import("shared/timetable")
local exams = import("shared/exams")

type Size = "short" | "tall"
type Attendance = { records: { any }, calculated_insights: boolean?, show_skip_advice: boolean? }
type Timetable = { slots: { any }, courses: { any }?, h24: boolean? }
type Exams = { exams: { any }, h24: boolean? }
type Window = { start: number, ["end"]: number }
-- The selected sheet, with date-specific variants resolved by MessSheet.items_for.
type MenuDay = { day: number, breakfast: { string }, lunch: { string }, snacks: { string }, dinner: { string } }
export type Menu = { month: number?, year: number?, days: { MenuDay }, windows: { Window }, h24: boolean? }

local WEEK = { "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun" }
local MONTH = { "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec" }
local MEALS = { "Breakfast", "Lunch", "Snacks", "Dinner" }

local function bounded(s: string): string
	if #s <= 256 then return s end
	-- Keep a complete UTF-8 prefix and reserve three bytes for the ellipsis.
	return s:sub(1, (utf8.offset(s, 0, 254) :: number) - 1) .. "…"
end

local function details(parts: { string }): string
	local out: { string } = {}
	for _, part in parts do
		if part ~= "" then table.insert(out, part) end
	end
	return bounded(table.concat(out, " · "))
end

local function clock(minute: number, h24: boolean?): string
	local hour = minute // 60
	if h24 then return string.format("%02d:%02d", hour, minute % 60) end
	return string.format("%d:%02d %s", (hour + 11) % 12 + 1, minute % 60, if hour < 12 then "AM" else "PM")
end

local function range(w: Window, h24: boolean?): string
	return `{clock(w.start, h24)} – {clock(w["end"], h24)}`
end

local function date(day: number): string
	local _, month, dom = time.civil_date(day)
	return `{WEEK[time.weekday(day)]} {dom} {MONTH[month]}`
end

local function limit(size: Size): number
	return if size == "short" then 1 else 64
end

local function attendance_widget(data: Attendance?, size: Size): WidgetView
	if not data then return { title = "Attendance", route = "attendance", empty = "Open Vitap Mate to load your attendance" } end
	local courses = attendance.courses(data)
	if #courses == 0 then return { title = "Attendance", route = "attendance", empty = "No attendance yet" } end
	if data.calculated_insights then
		local order: { [any]: number } = {}
		for i, c in courses do order[c] = i end
		table.sort(courses, function(a: any, b: any)
			if (a.total == 0) ~= (b.total == 0) then return a.total > 0 end
			if a.debarred ~= b.debarred then return a.debarred end
			if a.safe ~= b.safe then return not a.safe end
			local x, y = a.can_skip - a.must_attend, b.can_skip - b.must_attend
			if x ~= y then return x < y end
			if a.percent ~= b.percent then return a.percent < b.percent end
			return order[a] < order[b]
		end)
	end
	local rows: { WidgetRow } = {}
	for i, c in courses do
		if i > limit(size) then break end
		local percent = if data.calculated_insights then (if c.total > 0 then c.percent else nil) else c.reported_percent
		local advice = if c.debarred then "Debarred"
			elseif c.total == 0 then "No classes yet"
			elseif not data.calculated_insights then `{c.attended}/{c.total}`
			elseif not c.safe or data.show_skip_advice then c.advice
			else `{c.sessions_attended}/{c.sessions_held}`
		local row: WidgetRow = {
			title = bounded(c.name), at = if percent then attendance.percent_label(percent) else "–",
			supporting = details({ advice, c.code, if c.kind == "lab" then "Lab" else "Theory" }),
			tone = if data.calculated_insights then attendance.TONES[c.band] elseif c.debarred then "danger" else "neutral",
		}
		table.insert(rows, row)
	end
	return { title = "Attendance", value = rows[1].at, rows = rows, route = "attendance" }
end

local function timetable_widget(data: Timetable?, today: number, minute: number, size: Size): WidgetView
	if not data then return { title = "Timetable", route = "timetable", empty = "Open Vitap Mate to load your timetable" } end
	local all = timetable.slots(data)
	local live, upcoming = timetable.live_next(all, today, minute)
	local focus = live or upcoming
	if not focus then return { title = "Timetable", route = "timetable", empty = "No classes coming up" } end
	local day, slot = focus.day, focus.slot
	local label = if live then "Now" elseif day == today then "Next" elseif day == today + 1 then "Tomorrow" else date(day)
	local rows: { WidgetRow } = {}
	local agenda = timetable.weekday_slots(all, time.weekday(day))
	-- Keep the highlighted class in the window even on very long schedules.
	local first = math.max(1, (table.find(agenda, slot) or 1) - limit(size) + 1)
	for i = first, math.min(#agenda, first + limit(size) - 1) do
		local s = agenda[i]
		local row: WidgetRow = {
			title = bounded(s.name), supporting = bounded(s.room), at = range(s, data.h24),
			tone = if s == slot then "accent" else "neutral",
		}
		table.insert(rows, row)
	end
	local change = if day > today then time.ist_unix_ms(today + 1, 0)
		else time.ist_unix_ms(day, if live then slot["end"] else slot.start)
	return { title = label, value = bounded(slot.name), rows = rows, route = "timetable", next_ms = change }
end

local function live_card(data: Timetable?, today: number, minute: number): LiveCardView?
	if not data then return nil end
	local slots = timetable.weekday_slots(timetable.slots(data), time.weekday(today))
	local previousEnd: number? = nil
	for _, s in slots do
		if s["end"] <= minute then
			previousEnd = s["end"]
			continue
		end
		local live = s.start <= minute
		-- Match Live Updates: 30 minutes before the first class, then from the preceding bell.
		local from = if live then s.start else previousEnd or s.start - 30
		if minute < from then return nil end
		local place = (s.block .. " " .. s.room):match("^%s*(.-)%s*$") or ""
		local parts = { place, s.slot, range(s, data.h24) }
		if live then
			for _, later in slots do
				if later.start >= s["end"] then
					local where = if later.room ~= "" then ` in {later.room}` else ""
					table.insert(parts, `then {later.name} at {clock(later.start, data.h24)}{where}`)
					break
				end
			end
		end
		return {
			title = bounded(if live then s.name else `Next: {s.name}`), text = details(parts),
			icon = "calendar-clock", tone = if s.kind == "lab" then "lab" else "accent", route = "timetable",
			from_ms = time.ist_unix_ms(today, from), to_ms = time.ist_unix_ms(today, if live then s["end"] else s.start),
		}
	end
	return nil
end

type Scheduled = { exam: string, paper: any, day: number, finish: number, order: number }

local function exams_widget(data: Exams?, now_ms: number, size: Size): WidgetView
	if not data then return { title = "Exams", route = "exams", empty = "Open Vitap Mate to load your exams" } end
	local today, minute = time.ist_day_and_minute(now_ms)
	local groups = exams.groups(data, today, minute)
	local ahead: { Scheduled } = {}
	local change = time.ist_unix_ms(today + 1, 0)
	for _, group in groups do
		for _, p in group.papers do
			-- The widget keeps a paper visible through its end, even after the screen marks it written.
			local finish = p["end"] or p.start or 1440
			if not p.day or p.day < today or (p.day == today and finish <= minute) then continue end
			if p.day == today then change = math.min(change, time.ist_unix_ms(today, finish)) end
			table.insert(ahead, { exam = group.name, paper = p, day = p.day, finish = finish, order = #ahead })
		end
	end
	if #ahead == 0 then return { title = "Exams", route = "exams", empty = "No exams coming up" } end
	table.sort(ahead, function(a: Scheduled, b: Scheduled)
		if a.day ~= b.day then return a.day < b.day end
		if a.paper.start ~= b.paper.start then return (a.paper.start or -1) < (b.paper.start or -1) end
		return a.order < b.order
	end)
	local rows: { WidgetRow } = {}
	for i, entry in ahead do
		if i > limit(size) then break end
		local p = entry.paper
		local seat = p.seat or (if p.seat_no then `Seat {p.seat_no}` else "")
		local at = if p.start then clock(p.start, data.h24) else p.session or ""
		local row: WidgetRow = {
			title = bounded(p.name), at = details({ date(entry.day), at }),
			supporting = details({ entry.exam, p.venue or "", seat }),
			tone = if entry.day == today then "danger" else p.tone,
		}
		table.insert(rows, row)
	end
	local days = ahead[1].day - today
	local countdown = if days == 0 then "today" elseif days == 1 then "tomorrow" else `in {days} days`
	return { title = bounded(`{ahead[1].exam} {countdown}`), value = rows[1].title, rows = rows, route = "exams", next_ms = change }
end

local function mess_widget(data: Menu?, today: number, minute: number, size: Size): WidgetView
	if not data or #data.windows ~= 4 or #data.days == 0 then
		return { title = "Mess", route = "mess", empty = "No mess menu yet · Tap to add" }
	end
	local focus = 1
	while focus <= 4 and minute >= data.windows[focus]["end"] do focus += 1 end
	local tomorrow = focus > 4
	if tomorrow then focus = 1 end
	local day = if tomorrow then today + 1 else today
	local year, month, dom = time.civil_date(day)
	local dishes: { { string } } = {}
	if (not data.month or data.month == month) and (not data.year or data.year == year) then
		for _, d in data.days do
			if d.day == dom then
				dishes = { d.breakfast, d.lunch, d.snacks, d.dinner }
				break
			end
		end
	end
	local window = data.windows[focus]
	local live = not tomorrow and minute >= window.start
	local label = if tomorrow then "Tomorrow" elseif live then "Now" else "Next"
	local rows: { WidgetRow } = {}
	for i, meal in MEALS do
		if size == "short" and focus ~= i then continue end
		local items = table.concat(dishes[i] or {}, ", ")
		local row: WidgetRow = {
			title = meal, at = range(data.windows[i], data.h24),
			supporting = if items == "" then "Not on the menu" else bounded(items),
			tone = if focus == i then "accent" else "neutral",
		}
		table.insert(rows, row)
	end
	local change = if tomorrow then time.ist_unix_ms(day, 0) else time.ist_unix_ms(day, if live then window["end"] else window.start)
	return { title = label, value = MEALS[focus], rows = rows, route = "mess", next_ms = change }
end

return {
	attendance_widget = attendance_widget, timetable_widget = timetable_widget,
	exams_widget = exams_widget, mess_widget = mess_widget, live_card = live_card,
}
