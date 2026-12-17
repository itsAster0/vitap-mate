--!strict

type Columns = { [string]: number }
type Record = { serial: string, date: string, slot: string, day_time: string, status: string, remark: string }
type FullAttendanceData = {
	records: { Record }, semester_id: string, course_id: string, course_type: string, update_time: number,
}

local usual: Columns = { serial = 1, date = 2, slot = 3, day_time = 4, status = 5, remark = 6 }

local function header(cells: { string }): Columns?
	local h: { string } = {}
	for i, cell in cells do h[i] = html.normalize_header(cell) end
	local date = html.find_header(h, { "date", "attendance date", "class date" }, { "date" })
	local status = html.find_header(h, { "status", "attendance status" }, { "status" })
	if not date or not status or date == status then return nil end
	local slot = html.find_header(h, { "slot" }, { "slot" })
	local day = html.find_header(h, { "day / time", "day/time", "day" }, { "day", "timing" })
	local class = slot or day
	if not class or class == date or class == status then return nil end
	local cols: Columns = { date = date, status = status }
	if slot then cols.slot = slot end
	if day then cols.day_time = day end
	local serial = html.find_header(h, { "sl.no", "sl. no", "sl no", "s.no", "s. no", "sr.no", "#" }, { "serial" })
	local remark = html.find_header(h, { "remark", "remarks" }, { "remark" })
	if serial then cols.serial = serial end
	if remark then cols.remark = remark end
	if #cells < 6 then return cols end
	for key, index in cols do
		if usual[key] ~= index then return cols end
	end
	return usual
end

local function isDate(value: string): boolean
	local parts = value:gsub("[-/. ]", "-"):split("-")
	if not parts[3] or not parts[1]:match("^%d+$") or not parts[3]:match("^%d+$") then return false end
	return parts[2]:match("^%d+$") ~= nil or time.parse_month(parts[2]) ~= nil
end

local function record(cells: { string }, found: Columns?): Record?
	local cols = found or usual
	for _, index in cols do
		if index > #cells then return nil end
	end
	local function field(key: string): string
		return html.compact_text(cells[cols[key]] or "")
	end
	local serial, date, status = field("serial"), field("date"), field("status")
	-- Numbered rows above the header can describe the course itself.
	if not isDate(date) then
		if not serial:match("^%d+%.*$") then return nil end
		if not found and not table.find({ "present", "absent", "on duty", "od" }, status:lower()) then return nil end
	end
	return {
		serial = serial, date = date, status = status,
		slot = field("slot"), day_time = field("day_time"), remark = field("remark"),
	}
end

local function required(value: string): string
	local trimmed = value:match("^%s*(.-)%s*$") or ""
	assert(#trimmed > 0 and #trimmed <= 256, "Invalid page argument")
	return trimmed
end

local function parse(raw: string, args: { [string]: string }): FullAttendanceData
	local records: { Record } = json.decode("[]")
	local cols: Columns? = nil
	for _, row in html.rows_all(raw) do
		local item = if row.is_th_only then nil else record(row.cells, cols)
		if item then
			table.insert(records, item)
		else
			cols = header(row.cells) or cols
		end
	end
	return {
		records = records, semester_id = required(args.semester), update_time = time.now_secs(),
		course_id = required(args.course_id), course_type = required(args.course_type),
	}
end

local function slotKey(row: Record): string
	return text.collapse_ws(row.date) .. "\0" .. text.collapse_ws(row.slot):upper()
end

local function normalized(status: string): string
	return (text.collapse_ws(status):upper():gsub(" ", ""))
end

-- Cancel unchanged rows first. VTOP can list more than one class in the same slot.
local function diff(before: FullAttendanceData, after: FullAttendanceData): { ChangeDraft }
	local old: { [string]: { string } } = {}
	for _, row in before.records do
		local key = slotKey(row)
		if not old[key] then old[key] = {} end
		local status = normalized(row.status)
		if status ~= "" and status ~= "-" then table.insert(old[key], row.status) end
	end
	local remaining: { [string]: { Record } } = {}
	local order: { string } = {}
	for _, row in after.records do
		local key = slotKey(row)
		if not old[key] then continue end
		if not remaining[key] then
			remaining[key] = {}
			table.insert(order, key)
		end
		local status = normalized(row.status)
		if status == "" or status == "-" then continue end
		local matched = false
		for i, was in old[key] do
			if normalized(was) == status then
				table.remove(old[key], i)
				matched = true
				break
			end
		end
		if not matched then table.insert(remaining[key], row) end
	end
	local changes: { ChangeDraft } = json.decode("[]")
	for _, key in order do
		for i, row in remaining[key] do
			if not old[key][i] then break end
			local was, now = text.collapse_ws(old[key][i]), text.collapse_ws(row.status)
			local absent = now:lower() == "absent"
			local tone: "danger" | "positive" | "neutral" = if absent then "danger" elseif was:lower() == "absent" then "positive" else "neutral"
			-- The detail response carries a VTOP course id, not a summary course code.
			local change: ChangeDraft = {
				kind = "attendance", title = `{after.course_id} ({after.course_type})`,
				body = `Attendance corrected · {row.date}: {was:lower()} → {now:lower()}`,
				urgent = absent, delta = { before = was, after = now, tone = tone },
			}
			table.insert(changes, change)
		end
	end
	return changes
end

return vtop_page({
	name = "full_attendance",
	title = "Attendance details",
	args = { "course_id", "course_type" },
	version = 1,
	fetch = function(ctx: VtopReadCtx): string
		local semester = required(ctx.semester or "")
		return ctx:post("/vtop/processViewAttendanceDetail", {
			{ "_csrf", ctx.csrf }, { "semesterSubId", semester }, { "registerNumber", ctx.regno },
			{ "courseId", required(ctx.args.course_id) }, { "courseType", required(ctx.args.course_type) }, { "authorizedID", ctx.regno },
		}).body
	end,
	parse = parse,
	is_empty = function(data: FullAttendanceData): boolean
		return #data.records == 0
	end,
	diff = diff,
})
