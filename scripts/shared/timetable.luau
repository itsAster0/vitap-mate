--!strict
-- A weekly schedule. Weekdays use time.weekday (Monday = 1), dates use IST epoch days.
type RawCourse = { course_code: string, course_type: string, name: string, credits: string? }
type RawSlot = RawCourse & {
	day: string, start_time: string, end_time: string, kind: string, slot: string,
	room_no: string, block: string, faculty: string,
}
export type TimetableData = { slots: { RawSlot }, courses: { RawCourse }? }
export type ClassSlot = {
	day: number, start: number, ["end"]: number, code: string, key: string, name: string,
	kind: "theory" | "lab", slot: string, room: string, block: string, faculty: string, credits: number?,
}
export type Course = { code: string, name: string, credits: number, sessions: number, minutes: number }
export type Gap = { from: number, to: number, minutes: number }
export type Meeting = { day: number, slot: ClassSlot }

local function trim(s: string): string
	return s:match("^%s*(.-)%s*$") or ""
end

local function classify(raw: string): "lab" | "project" | "theory"
	local kind = trim(raw):upper()
	if kind == "EPJ" or kind == "PJT" or kind:find("PROJECT") then return "project" end
	return if kind == "LO" or kind:find("LA$") or kind:find("LAB") then "lab" else "theory"
end

local function course_key(code: string, course_type: string): string
	return trim(code) .. "." .. classify(course_type)
end

local function minutes(raw: string): number?
	local clock = trim(raw):upper()
	local suffix = clock:match("[AP]M$")
	if suffix then clock = trim(clock:sub(1, -3)) end
	local h, m = clock:match("^(%d+)%s*:%s*(%d+)$")
	local hour = tonumber(h or (if suffix then clock:match("^%d+$") else ""))
	local minute = tonumber(m or "0") or 0
	if not hour or minute >= 60 then return nil end
	if suffix == "PM" and hour ~= 12 then hour += 12 end
	if suffix == "AM" and hour == 12 then hour = 0 end
	return if hour < 24 then hour * 60 + minute else nil
end

local function faculty(raw: string): string
	local name = trim(raw:match("^(.+)%-") or raw)
	if name ~= name:upper() then return name end
	local words: { string } = {}
	for word in name:gmatch("%S+") do
		table.insert(words, if word:find(".", 1, true) then word else word:sub(1, 1) .. word:sub(2):lower())
	end
	return table.concat(words, " ")
end

local DAYS = { "MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN" }

local function slots(data: TimetableData): { ClassSlot }
	local credits: { [string]: number } = {}
	for _, c in data.courses or {} do
		local key = course_key(c.course_code, c.course_type)
		credits[key] = credits[key] or tonumber(c.credits or "")
	end
	local all: { ClassSlot } = {}
	local order: { [ClassSlot]: number } = {}
	for i, s in data.slots do
		local day = table.find(DAYS, trim(s.day):upper():sub(1, 3))
		local start, finish = minutes(s.start_time), minutes(s.end_time)
		if not day or not start or not finish then continue end
		local lab = s.kind == "Lab"
		local key = if lab then trim(s.course_code) .. ".lab" else course_key(s.course_code, s.course_type)
		local slot: ClassSlot = {
			day = day, start = start, ["end"] = finish, code = s.course_code, name = s.name, key = key,
			kind = if lab then "lab" else "theory", room = s.room_no, block = s.block, slot = s.slot,
			faculty = faculty(s.faculty), credits = credits[key] or tonumber(s.credits or ""),
		}
		order[slot] = i
		table.insert(all, slot)
	end
	table.sort(all, function(a: ClassSlot, b: ClassSlot)
		if a.day ~= b.day then return a.day < b.day end
		if a.start ~= b.start then return a.start < b.start end
		return order[a] < order[b]
	end)
	local merged: { ClassSlot } = {}
	for _, s in all do
		local prev = merged[#merged]
		if prev and prev.day == s.day and prev.kind == "lab" and s.kind == "lab" and prev.code == s.code then
			prev["end"] = s["end"]
			prev.slot ..= "+" .. s.slot
		else
			table.insert(merged, s)
		end
	end
	return merged
end

local function weekday_slots(all: { ClassSlot }, weekday: number): { ClassSlot }
	local out: { ClassSlot } = {}
	for _, s in all do
		if s.day == weekday then table.insert(out, s) end
	end
	return out
end

--- The current class and the next start, including next week's first meeting.
local function live_next(all: { ClassSlot }, today: number, minute: number): (Meeting?, Meeting?)
	local live: Meeting? = nil
	for day = today, today + 7 do
		local weekday = time.weekday(day)
		for _, s in all do
			if s.day ~= weekday then continue end
			if day > today or s.start > minute then return live, { day = day, slot = s } end
			if minute < s["end"] and not live then live = { day = day, slot = s } end
		end
	end
	return live, nil
end

--- Pass a single day's classes, with optional common bounds for a week of bars.
local function day_bar(day: { ClassSlot }, clock: boolean?, from: number?, to: number?): SpanBarProps?
	if #day == 0 then return nil end
	local spans: { BarSpan } = {}
	local last = day[1]["end"]
	for _, s in day do
		last = math.max(last, s["end"])
		local span: BarSpan = { from = s.start, to = s["end"], tone = if s.kind == "lab" then "lab" else "accent" }
		table.insert(spans, span)
	end
	return { from = from or day[1].start, to = to or last, spans = spans, clock = clock }
end

local function free_gaps(day: { ClassSlot }): { Gap }
	local gaps: { Gap } = {}
	local last: number? = nil
	for _, s in day do
		if last and s.start - last >= 20 then
			table.insert(gaps, { from = last, to = s.start, minutes = s.start - last })
		end
		last = math.max(last or 0, s["end"])
	end
	return gaps
end

--- One row per code. Count registration components once, including projects without slots.
local function courses(data: TimetableData, all: { ClassSlot }): { Course }
	local out: { Course } = {}
	local by_code: { [string]: Course } = {}
	local seen: { [string]: boolean } = {}
	local function course(code: string, name: string): Course
		if not by_code[code] then
			local c = { code = code, name = name, credits = 0, sessions = 0, minutes = 0 }
			table.insert(out, c)
			by_code[code] = c
		end
		return by_code[code]
	end
	for _, raw in data.courses or {} do
		local code = trim(raw.course_code):upper()
		local key = code .. "|" .. trim(raw.course_type):upper()
		if seen[key] or code == "" then continue end
		seen[key] = true
		course(code, raw.name).credits += tonumber(raw.credits or "") or 0
	end
	local registered = table.clone(by_code)
	for _, s in all do
		local code = trim(s.code):upper()
		local c = course(code, s.name)
		c.sessions += 1
		c.minutes += s["end"] - s.start
		if not registered[code] and not seen[s.key] then
			c.credits += s.credits or 0
			seen[s.key] = true
		end
	end
	return out
end

return {
	classify = classify, course_key = course_key, minutes = minutes, slots = slots,
	weekday_slots = weekday_slots, live_next = live_next, day_bar = day_bar, free_gaps = free_gaps, courses = courses,
}
