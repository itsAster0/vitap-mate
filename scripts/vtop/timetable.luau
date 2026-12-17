--!strict
-- The registration table supplies the names, faculty and component credits missing from the grid.
type Course = { course_code: string, name: string, course_type: string, credits: string }
type Slot = {
	serial: string, day: string, slot: string, course_code: string, course_type: string, room_no: string,
	block: string, start_time: string, end_time: string, name: string, kind: string, faculty: string, credits: string,
}
type TimetableData = { slots: { Slot }, courses: { Course }, semester_id: string, update_time: number }
type Registration = {
	names: { [string]: string }, faculty: { [string]: string }, credits: { [string]: string },
}
local schedule: { course_key: (string, string) -> string } = import("shared/timetable")

local function trim(s: string): string
	return s:match("^%s*(.-)%s*$") or ""
end

local function register(src: string, reg: Registration, courses: { Course })
	local course, credits, faculty = 3, 4, 9
	local seen: { [string]: boolean } = {}
	for _, row in html.rows_all(src) do
		local cells = row.cells
		if row.is_th_only then
			if #cells < 5 then continue end
			local h: { string } = {}
			for i, cell in cells do h[i] = html.normalize_header(cell) end
			local c = html.find_header(h, { "course" })
			local cr = html.find_header(h, { "l t p j c" }, { "credit" })
			local f = html.find_header(h, {}, { "faculty" })
			if c and cr and f then course, credits, faculty = c, cr, f end
			continue
		end
		if #cells < math.max(course, credits, faculty) then continue end
		local prefix, rest = html.compact_text(cells[course]):match("^([^%-]+)%-(.+)$")
		if not prefix or not rest then continue end
		local code = trim(prefix)
		local title, component = rest:match("^(.*)%((.*)$")
		local name = trim(title or "")
		local kind = trim((trim(component or ""):gsub("%)+$", "")))
		local credit = html.word_text(cells[credits]):match("%S+$") or ""
		local key = schedule.course_key(code, kind)
		reg.names[code] = reg.names[code] or name
		reg.faculty[key] = reg.faculty[key] or html.compact_text(cells[faculty])
		reg.credits[key] = credit
		local id = code .. "|" .. kind
		if not seen[id] then
			seen[id] = true
			table.insert(courses, { course_code = code, name = name, course_type = kind, credits = credit })
		end
	end
end

local DAYS = { "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY", "SATURDAY", "SUNDAY" }
local function weekday(label: string): boolean
	if #label < 3 then return false end
	for _, day in DAYS do
		if day:sub(1, #label) == label:upper() then return true end
	end
	return false
end

local KINDS: { [string]: string } = { THEORY = "Theory", LAB = "Lab" }
type Period = { start: string, finish: string }
type Grid = {
	index: number, day: string, header: string?, labelled: boolean, times: { [string]: { Period } },
}

local function grid_row(cells: { string }, grid: Grid, reg: Registration, slots: { Slot })
	if #cells <= 6 then return end
	local lead, second = html.compact_text(cells[1]), html.compact_text(cells[2]):upper()
	local kind: string? = KINDS[lead:upper()]
	local action, offset = "classes", 0
	if kind then
		if second == "START" or second == "END" then
			action, offset = second, 1
		elseif not weekday(grid.day) then
			kind = nil
		end
	elseif lead:upper() == "END" then
		kind, action = grid.header, "END"
	elseif weekday(lead) then
		kind, offset = KINDS[second] or (if grid.labelled then "Theory" else nil), 1
	end
	if not kind then
		-- Unlabelled grids have two pairs of time rows, then one pair per day.
		if grid.labelled or (grid.index < 4 and grid.header) then return end
		local first = grid.index % 2 == 0
		offset = if first then 1 else 0
		if grid.index < 4 then
			action = if first then "START" else "END"
			kind = if grid.index < 2 then "Theory" else "Lab"
		else
			action, kind = "classes", if first then "Theory" else "Lab"
		end
	elseif action == "START" then
		grid.header = kind :: string
	elseif action == "classes" then
		grid.labelled = true
	end
	grid.index += 1
	local times = grid.times[kind :: string]
	if action == "START" then table.clear(times) end
	if action == "classes" and offset == 1 then grid.day = lead end
	for column = 1, #cells - offset - 1 do
		local value = html.compact_text(cells[column + offset + 1])
		local period = times[column]
		if action == "START" then
			times[column] = { start = value, finish = "" }
		elseif action == "END" then
			if period then period.finish = value end
		elseif #value > 5 then
			local parts = value:split("-")
			local count = 0
			for _, part in parts do if part ~= "" then count += 1 end end
			if count < 3 then continue end
			local code, component = trim(parts[2]), trim(parts[3])
			local key = if kind == "Lab" then code .. ".lab" else schedule.course_key(code, component)
			table.insert(slots, {
				serial = tostring(column), day = grid.day, slot = trim(parts[1]), course_code = code,
				course_type = component, room_no = trim(parts[4] or ""), kind = kind :: string,
				block = (parts[5] or "") .. (if parts[6] then " " .. parts[6] else ""),
				start_time = if period then period.start else "", end_time = if period then period.finish else "",
				name = reg.names[code] or "", faculty = reg.faculty[key] or "", credits = reg.credits[key] or "",
			})
		end
	end
end

local function parse(raw: string, args: { [string]: string }): TimetableData
	local slots: { Slot } = json.decode("[]")
	local courses: { Course } = json.decode("[]")
	local reg: Registration = { names = {}, faculty = {}, credits = {} }
	local grid: Grid = { day = "", index = 0, labelled = false, times = { Theory = {}, Lab = {} } }
	local named = raw:find("timeTableStyle", 1, true)
	for i, t in html.tables(raw) do
		if t.attrs.id == "timeTableStyle" or (not named and i == 2) then
			for _, row in html.rows(t.inner) do grid_row(row.cells, grid, reg, slots) end
			if #slots > 0 then break end
		elseif #courses == 0 and (named or i == 1) then
			register(t.inner, reg, courses)
		end
	end
	return { slots = slots, courses = courses, semester_id = args.semester or "", update_time = time.now_secs() }
end

-- Changes are grouped by course, including the two halves of a lab moving rooms together.
type Move = { from: string, to: string }
type Changes = {
	slot: Slot, added: { { when: string, room: string } }, removed: { string },
	moved: { [string]: Move & { times: { string } } }, faculty: Move?,
}

local function sorted<T>(map: { [string]: T }): { string }
	local keys: { string } = {}
	for key in map do table.insert(keys, key) end
	table.sort(keys)
	return keys
end

local function tidy(s: string): string
	return text.collapse_ws(s):upper()
end

local function places(data: TimetableData): { [string]: Slot }
	local out: { [string]: Slot } = {}
	for _, s in data.slots do
		out[table.concat({ tidy(s.day), tidy(s.start_time), tidy(s.end_time), tidy(s.slot), tidy(s.course_code) }, "|")] = s
	end
	return out
end

local function room_key(s: Slot): string
	local block = tidy(s.block):gsub(" ALL$", "")
	return ((block .. tidy(s.room_no)):gsub("[%s%-]", ""))
end

local function draft(code: string, c: Changes): ChangeDraft
	local lines: { string } = {}
	local moves = sorted(c.moved)
	local faculty = c.faculty
	local delta: ChangeDelta? = nil
	for _, added in c.added do
		table.insert(lines, "+ " .. added.when .. (if added.room == "" then "" else " · " .. added.room))
		delta = { after = added.when, label = "Class added", tone = "neutral" }
	end
	for _, key in moves do
		local move = c.moved[key]
		local when = table.concat(move.times, ", ")
		table.insert(lines, `{when} room {move.from} → {move.to}`)
		delta = { before = move.from, after = move.to, label = when, tone = "warning" }
	end
	if faculty then
		table.insert(lines, `faculty {faculty.from} → {faculty.to}`)
		delta = { before = faculty.from, after = faculty.to, label = "Faculty", tone = "warning" }
	end
	for _, when in c.removed do
		table.insert(lines, "− " .. when)
		delta = { after = when, label = "Class removed", tone = "warning" }
	end
	if #lines == 2 and #c.added == 1 and #c.removed == 1 then
		delta = { before = c.removed[1], after = c.added[1].when, label = "Moved", tone = "warning" }
	elseif #lines > 1 then
		delta = { after = `{#lines} changes`, tone = "warning" }
	end
	local name = text.collapse_ws(c.slot.name)
	return {
		kind = "timetable", title = if name == "" then trim(c.slot.course_code) else name,
		body = "Timetable changed · " .. table.concat(lines, ", "),
		course_key = schedule.course_key(code, c.slot.course_type), delta = delta :: ChangeDelta?,
	}
end

local function diff(before: TimetableData, after: TimetableData): { ChangeDraft }
	local out: { ChangeDraft } = json.decode("[]")
	if #before.slots == 0 or #after.slots == 0 then return out end
	local old, new = places(before), places(after)
	local changes: { [string]: Changes } = {}
	local function entry(s: Slot): Changes
		local code = tidy(s.course_code)
		if not changes[code] then changes[code] = { slot = s, added = {}, removed = {}, moved = {} } end
		return changes[code]
	end
	local function when(s: Slot): string
		return trim(s.day) .. " " .. trim(s.start_time)
	end
	for _, key in sorted(new) do
		local s, was = new[key], old[key]
		local room = tidy(s.block .. " " .. s.room_no)
		if not was then
			table.insert(entry(s).added, { when = when(s), room = room })
			continue
		end
		if room_key(s) ~= room_key(was) then
			local from = tidy(was.block .. " " .. was.room_no)
			local moved = entry(s).moved
			local id = from .. "\0" .. room
			if not moved[id] then moved[id] = { from = from, to = room, times = {} } end
			table.insert(moved[id].times, when(s))
		end
		local a, b = text.collapse_ws(was.faculty), text.collapse_ws(s.faculty)
		if a ~= "" and a ~= "-" and b ~= "" and b ~= "-" and a:upper():gsub(" ", "") ~= b:upper():gsub(" ", "") then
			local c = entry(s)
			c.faculty = c.faculty or { from = a, to = b }
		end
	end
	for _, key in sorted(old) do
		if not new[key] then table.insert(entry(old[key]).removed, when(old[key])) end
	end
	for _, code in sorted(changes) do table.insert(out, draft(code, changes[code])) end
	return out
end

return vtop_page({
	name = "timetable", title = "Timetable", version = 1,
	fetch = function(ctx: VtopReadCtx): string
		local semester = assert(ctx.semester, "Timetable requires a semester")
		return ctx:post("/vtop/processViewTimeTable", {
			{ "_csrf", ctx.csrf }, { "semesterSubId", semester }, { "authorizedID", ctx.regno },
		}).body
	end,
	parse = parse,
	is_empty = function(data: TimetableData): boolean return #data.slots == 0 end,
	diff = diff,
})
