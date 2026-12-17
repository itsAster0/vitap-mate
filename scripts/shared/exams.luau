--!strict
-- Scheduled papers in IST. As in vtop-analytics, a paper counts as written at its start.
type Fields = { [string]: string }
type Schedule = { exams: { { exam_type: string, records: { Fields } } } }
export type Paper = {
	key: string, code: string, name: string, kind: string, course_type: string, slot: string,
	day: number?, start: number?, ["end"]: number?, reporting: number?, session: string?,
	venue: string?, seat: string?, seat_no: string?, target_ms: number?,
	done: boolean, status: string, tone: Tone,
}
export type Group = { name: string, papers: { Paper } }
local schedule: { minutes: (string) -> number?, course_key: (string, string) -> string } = import("shared/timetable")

local function trim(s: string): string
	return s:match("^%s*(.-)%s*$") or ""
end

local function value(s: string): string?
	local v = trim(s)
	return if v == "" or v == "-" then nil else v
end

local function history_day(s: string): number?
	local parts = s:split("-")
	if #parts < 3 then return nil end
	local day, year = tonumber(trim(parts[1]):match("^%+?%d+$") or ""), tonumber(trim(parts[3]):match("^%+?%d+$") or "")
	local name = trim(parts[2])
	local month = tonumber(name:match("^%+?%d+$") or "") or time.parse_month(name)
	if not day or day < 1 or not year or year > 1000000 or not month or month < 1 or month > 12 then return nil end
	if day > (time.days_in_month(year, month) or 0) then return nil end
	return time.day_number(day, month, year)
end

local ROMAN = { "I", "II", "III", "IV" }
local function exam_name(raw: string): string
	local name = trim(raw)
	local upper = name:upper()
	if upper == "FINAL ASSESSMENT TEST" or upper == "FAT" then return "FAT" end
	local n = upper:match("^CAT%s*%-*%s*(.*)$")
	if n and n:match("^[1-4]$") then return "CAT-" .. ROMAN[tonumber(n) :: number] end
	if n and n:match("^[IVX]+$") then return "CAT-" .. n end
	return (name:gsub(" %- ", "-"))
end

local function rank(name: string): number
	if name == "CAT" then return 1 end
	if name:sub(1, 4) == "CAT-" then return table.find(ROMAN, name:sub(5)) or 5 end
	return if name:find("FAT") then 10 else 20
end

local function seat(raw: string): string?
	local place = value(raw)
	if not place then return nil end
	local row, col = place:upper():match("^R(%d+)C(%d+)$")
	return if row and col then `R{row} · C{col}` else place
end

local function status(day: number?, start: number?, today: number, minute: number): (string, Tone, boolean)
	if not day then return "Date not posted", "neutral", false end
	if day < today or (day == today and (start or 1439) <= minute) then return "Done", "neutral", true end
	if day == today then return "Today", "danger", false end
	if day == today + 1 then return "Tomorrow", "warning", false end
	return `In {day - today} days`, "accent", false
end

local function paper(r: Fields, today: number, minute: number): Paper
	local code, kind = trim(r.course_code), trim(r.course_type)
	local key = schedule.course_key(code, kind)
	local day = history_day(r.exam_date)
	local first, last = r.exam_time:match("^(.-)%-(.*)$")
	local start = schedule.minutes(first or r.exam_time)
	local label, tone, done = status(day, start, today, minute)
	return {
		key = key, code = code, name = trim(r.course_name), course_type = kind,
		kind = if key:sub(-4) == ".lab" then "lab" else "theory", slot = value(r.slot) or "",
		day = day, start = start, ["end"] = if last then schedule.minutes(last) else nil,
		reporting = schedule.minutes(r.reporting_time), session = value(r.exam_session),
		venue = value(r.venue), seat = seat(r.seat_location), seat_no = value(r.seat_no),
		status = label, tone = tone, done = done,
		target_ms = if day and start then time.ist_unix_ms(day, start) else nil,
	}
end

--- Return the groups and the one-based index to open (nil for no papers).
local function groups(data: Schedule, today: number, minute: number): ({ Group }, number?)
	local out: { Group } = {}
	local order: { [Paper]: number } = {}
	local source: { [Group]: number } = {}
	for i, raw in data.exams do
		if #raw.records == 0 then continue end
		local papers: { Paper } = {}
		local seen: { [string]: boolean } = {}
		for j, record in raw.records do
			local p = paper(record, today, minute)
			if seen[p.key] then p.key ..= "." .. p.slot end
			seen[p.key] = true
			order[p] = j
			table.insert(papers, p)
		end
		table.sort(papers, function(a: Paper, b: Paper)
			if a.day ~= b.day then return (a.day or math.huge) < (b.day or math.huge) end
			if a.start ~= b.start then return (a.start or math.huge) < (b.start or math.huge) end
			return order[a] < order[b]
		end)
		local group = { name = exam_name(raw.exam_type), papers = papers }
		source[group] = i
		table.insert(out, group)
	end
	table.sort(out, function(a: Group, b: Group)
		local x, y = a.papers[1], b.papers[1]
		if x.day ~= y.day then return (x.day or math.huge) < (y.day or math.huge) end
		if x.day and x.start ~= y.start then return (x.start or math.huge) < (y.start or math.huge) end
		if rank(a.name) ~= rank(b.name) then return rank(a.name) < rank(b.name) end
		return source[a] < source[b]
	end)
	for i, group in out do
		for _, p in group.papers do if not p.done then return out, i end end
	end
	return out, if #out > 0 then #out else nil
end

return { groups = groups, history_day = history_day, exam_name = exam_name, seat = seat, status = status }
