--!strict
type Record = { [string]: string }
type Group = { exam_type: string, records: { Record } }
type ExamScheduleData = { exams: { Group }, semester_id: string, update_time: number }
type Columns = { [string]: number }
local exams: { history_day: (string) -> number? } = import("shared/exams")
local schedule: { course_key: (string, string) -> string } = import("shared/timetable")

local LABELS: { { key: string, exact: { string }, contains: { string } } } = {
	{ key = "serial", exact = { "s.no", "s. no", "sl.no", "sl. no", "sl no", "sr.no", "#" }, contains = { "serial" } },
	{ key = "course_code", exact = { "course code" }, contains = { "course code" } },
	{ key = "course_name", exact = { "course title", "course name" }, contains = { "course title", "course name" } },
	{ key = "course_type", exact = { "course type", "type" }, contains = { "course type" } },
	{ key = "course_id", exact = { "class id" }, contains = { "class id" } },
	{ key = "slot", exact = { "slot" }, contains = { "slot" } },
	{ key = "exam_date", exact = { "exam date", "date" }, contains = { "exam date" } },
	{ key = "exam_session", exact = { "exam session", "session" }, contains = { "session" } },
	{ key = "reporting_time", exact = { "reporting time" }, contains = { "reporting" } },
	{ key = "exam_time", exact = { "exam time", "time" }, contains = { "exam time" } },
	{ key = "venue", exact = { "venue" }, contains = { "venue" } },
	{ key = "seat_location", exact = { "seat location" }, contains = { "seat loc", "location" } },
	{ key = "seat_no", exact = { "seat no", "seat number" }, contains = { "seat no", "seat num" } },
}
local USUAL: Columns = {}
for i, field in LABELS do USUAL[field.key] = i end

local function header(cells: { string }): Columns?
	if #cells <= 2 then return nil end
	local headers: { string } = {}
	for i, cell in cells do headers[i] = html.normalize_header(cell) end
	local found: Columns = {}
	local unmoved = #cells >= #LABELS
	for i, field in LABELS do
		local index = html.find_header(headers, field.exact, field.contains)
		if index then
			found[field.key] = index
			if index ~= i then unmoved = false end
		end
	end
	local other = found.exam_date or found.venue
	if not found.course_code or not other or found.course_code == other then return nil end
	return if unmoved then USUAL else found
end

local function read(cells: { string }, columns: Columns): Record?
	local record: Record = {}
	for key in USUAL do
		local i = columns[key]
		if i and i > #cells then return nil end
		record[key] = if i then html.compact_text(cells[i]) else ""
	end
	return if record.course_code == "" and record.course_name == "" then nil else record
end

local function parse(raw: string, args: { [string]: string }): ExamScheduleData
	local rows = html.rows_all(raw)
	local headers: { [number]: Columns } = {}
	for i, row in rows do
		local found = header(row.cells)
		if found then headers[i] = found end
	end
	local groups: { Group } = json.decode("[]")
	local columns, in_table = USUAL, false
	for i, row in rows do
		if not next(headers) and i > 2 then in_table = true end
		if headers[i] then
			columns, in_table = headers[i], true
			continue
		end
		local class = " " .. text.collapse_ws(row.attrs.class or "") .. " "
		local marked = class:find(" panelHead-secondary ", 1, true)
		if row.is_th_only and not marked then continue end
		local cells = row.cells
		if #cells <= 2 then
			local title = html.compact_text(cells[1] or "")
			if title == "" then title = html.compact_text(cells[2] or "") end
			local lower = title:lower():gsub("^[* ]+", "")
			if title == "" or lower:match("^note") or lower:match("^total") then continue end
			if in_table or marked or title:lower():match("^[cf]at%f[%A]") then
				table.insert(groups, { exam_type = title, records = json.decode("[]") })
			end
		elseif not class:find(" tableHeader ", 1, true) then
			local record = read(cells, columns)
			if not record then continue end
			in_table = true
			if #groups == 0 then table.insert(groups, { exam_type = "", records = json.decode("[]") }) end
			table.insert(groups[#groups].records, record)
		end
	end
	return { exams = groups, semester_id = args.semester or "", update_time = time.now_secs() }
end

-- A class id can occur in several exams. Compare each paper within its exam.
type Paper = { exam: string, record: Record }
local function papers(data: ExamScheduleData): ({ [string]: Paper }, { string })
	local map: { [string]: Paper } = {}
	local keys: { string } = {}
	for _, group in data.exams do
		local exam = text.collapse_ws(group.exam_type)
		for _, r in group.records do
			local key = text.collapse_ws(r.course_id):upper() .. "|" .. exam:upper()
			if not map[key] then table.insert(keys, key) end
			map[key] = { exam = exam, record = r }
		end
	end
	table.sort(keys)
	return map, keys
end

local function trim(s: string): string
	return s:match("^%s*(.-)%s*$") or ""
end

local function posted(s: string): boolean
	return trim(s) ~= "" and trim(s) ~= "-"
end

local function normalized(s: string): string
	return if posted(s) then (text.collapse_ws(s):upper():gsub(" ", "")) else ""
end

local function joined(fields: { string }, fallback: string): string
	local out: { string } = {}
	for _, s in fields do if posted(s) then table.insert(out, trim(s)) end end
	return if #out == 0 then fallback else table.concat(out, " · ")
end

local MONTHS = { "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec" }
local function when(r: Record): string
	local day = exams.history_day(r.exam_date)
	local date = r.exam_date
	if day then
		local _, m, d = time.civil_date(day)
		date = `{d} {MONTHS[m]}`
	end
	return joined({ date, r.exam_time }, "Date not posted")
end

local function soon(r: Record, today: number): boolean
	local day = exams.history_day(r.exam_date)
	return day ~= nil and day >= today and day <= today + 7
end

local function draft(p: Paper, action: string, detail: string): ChangeDraft
	local r = p.record
	local name = text.collapse_ws(r.course_name)
	return {
		kind = "exams", title = if name == "" then trim(r.course_code) else name,
		body = p.exam .. " " .. action .. (if detail == "" then "" else " · " .. detail),
		course_key = schedule.course_key(r.course_code, r.course_type),
	}
end

local function update(p: Paper, was: Record, today: number): ChangeDraft?
	local r = p.record
	local function moved(field: string): boolean
		return normalized(r[field]) ~= normalized(was[field])
	end
	local date, clock = moved("exam_date"), moved("exam_time")
	local venue = normalized(r.venue):gsub("%-", "") ~= normalized(was.venue):gsub("%-", "")
	local seat = moved("seat_location") or moved("seat_no")
	local place = text.collapse_ws(r.seat_location .. " " .. r.seat_no)
	local parts: { string } = {}
	if date then
		local from = if posted(was.exam_date) then trim(was.exam_date) .. " → " else ""
		table.insert(parts, "date " .. from .. trim(r.exam_date))
	end
	if clock then table.insert(parts, "time " .. trim(r.exam_time)) end
	if moved("reporting_time") then table.insert(parts, "reporting " .. trim(r.reporting_time)) end
	if venue then table.insert(parts, "venue " .. trim(r.venue)) end
	if seat then table.insert(parts, trim("seat " .. place)) end
	if #parts == 0 then return nil end
	local change = draft(p, "updated", table.concat(parts, ", "))
	if (date and posted(was.exam_date)) or (clock and posted(was.exam_time)) then
		change.delta = { before = when(was), after = when(r), label = p.exam, tone = "warning" }
		change.urgent = soon(was, today) or soon(r, today)
	elseif date or clock then
		change.delta = { after = when(r), label = p.exam, tone = "neutral" }
	elseif venue and posted(r.venue) then
		change.delta = {
			before = if posted(was.venue) then text.collapse_ws(was.venue) else nil,
			after = text.collapse_ws(r.venue), label = p.exam, tone = "neutral",
		}
	elseif seat and posted(place) then
		change.delta = { after = "Seat " .. place, label = p.exam, tone = "neutral" }
	end
	return change
end

local function diff(before: ExamScheduleData, after: ExamScheduleData): { ChangeDraft }
	local out: { ChangeDraft } = json.decode("[]")
	local old, previous = papers(before)
	local new, current = papers(after)
	local active: { [string]: boolean } = {}
	local today = time.ist_today()
	for _, key in current do
		local p = new[key]
		active[p.exam] = true
		if old[key] then
			local change = update(p, old[key].record, today)
			if change then table.insert(out, change) end
		else
			local r = p.record
			local change = draft(p, "scheduled", joined({ r.exam_date, r.exam_time, r.venue }, "date not posted yet"))
			change.delta = { after = when(r), label = p.exam, tone = "neutral" }
			table.insert(out, change)
		end
	end
	-- VTOP rotating out a whole exam does not cancel its papers.
	for _, key in previous do
		local p = old[key]
		local day = exams.history_day(p.record.exam_date)
		if new[key] or not active[p.exam] or (day and day < today) then continue end
		local change = draft(p, "removed", "")
		change.delta = { before = when(p.record), after = "Removed", label = p.exam, tone = "danger" }
		change.urgent = soon(p.record, today)
		table.insert(out, change)
	end
	return out
end

return vtop_page({
	name = "exam_schedule", title = "Exam schedule", version = 1,
	fetch = function(ctx: VtopReadCtx): string
		local semester = assert(ctx.semester, "Exam schedule requires a semester")
		return ctx:post("/vtop/examinations/doSearchExamScheduleForStudent", {
			{ "authorizedID", ctx.regno }, { "semesterSubId", semester }, { "_csrf", ctx.csrf },
		}, { multipart = true }).body
	end,
	parse = parse,
	is_empty = function(data: ExamScheduleData): boolean return #data.exams == 0 end,
	diff = diff,
})
