--!strict
-- The attendance summary: one row a course and type. As `rust/vtop-proto/src/parser/attendance.rs`,
-- and its changes as `attendance` in `rust/vtop-analytics/src/changes_diff.rs`.

type Columns = { [string]: number }
type AttendanceRecord = {
	serial: string, category: string, course_name: string, course_code: string, course_type: string,
	faculty_detail: string, classes_attended: string, total_classes: string, attendance_percentage: string,
	attendence_fat_cat: string, debar_status: string, course_id: string,
}
type AttendanceData = { records: { AttendanceRecord }, semester_id: string, update_time: number }

-- `import` is untyped, so these repeat what `diff` reads of `shared/attendance`.
type Course = {
	key: string, code: string, name: string, kind: "theory" | "lab", attended: number, total: number,
	percent: number, reported_percent: number?, debarred: boolean, raw_debar_status: string,
}
type Attendance = {
	THRESHOLD: number,
	courses: (data: AttendanceData) -> { Course },
	percent_label: (percent: number) -> string,
}
local attendance: Attendance = import("shared/attendance")

-- VTOP's usual columns. Its rows may leave the FAT/CAT cell out.
local FULL: Columns = {
	serial = 1, category = 2, course_name = 3, course_code = 4, faculty_detail = 5,
	classes_attended = 6, total_classes = 7, attendance_percentage = 8, fat_cat = 9, debar_status = 10,
}
-- A usual row with its detail link and no FAT/CAT cell.
local MIN_CELLS = 10

-- Header texts of each column: exact ones, then parts. VTOP also has "Course Detail" for the name and
-- "Class Detail" for the code.
local LABELS: { [string]: { exact: { string }, contains: { string } } } = {
	serial = { exact = { "sl.no", "sl. no", "sl no", "s.no", "s. no", "sr.no", "#" }, contains = { "serial" } },
	category = { exact = { "category", "class group" }, contains = { "category", "class group" } },
	course_name = {
		exact = { "course name", "course title", "course detail" },
		contains = { "course name", "course title", "course detail" },
	},
	course_code = { exact = { "course code" }, contains = { "course code", "class detail" } },
	faculty_detail = { exact = {}, contains = { "faculty" } },
	classes_attended = { exact = { "attended classes", "classes attended" }, contains = { "attended" } },
	total_classes = { exact = { "total classes" }, contains = { "total" } },
	attendance_percentage = {
		exact = { "attendance percentage", "percentage", "attendance %" },
		contains = { "percentage", "attendance %" },
	},
	fat_cat = { exact = {}, contains = { "fat" } },
	debar_status = { exact = { "debar status" }, contains = { "debar" } },
}

--- `columns` for a row that leaves the FAT/CAT cell out.
local function without_fat_cat(columns: Columns): Columns
	local fat_cat = columns.fat_cat or math.huge
	local moved: Columns = {}
	for key, index in columns do
		if index ~= fat_cat then
			moved[key] = if index > fat_cat then index - 1 else index
		end
	end
	return moved
end

local USUAL_SHORT = without_fat_cat(FULL)

--- Whether every column in `found` sits where `known` has it.
local function agrees(found: Columns, known: Columns): boolean
	for key, index in found do
		if known[key] ~= index then return false end
	end
	return true
end

--- Moved or extra columns, from a header row of `width` cells. Without `columns`, VTOP's usual ones.
type Layout = { columns: Columns?, width: number }

--- The layout a header row describes, nil for any other row.
local function layout_of(cells: { string }): Layout?
	local headers: { string } = {}
	for i, cell in cells do
		headers[i] = html.normalize_header(cell)
	end
	local columns: Columns = {}
	for key, label in LABELS do
		local index = html.find_header(headers, label.exact, label.contains)
		if index then columns[key] = index end
	end
	local attended, course = columns.classes_attended, columns.course_code or columns.course_name
	-- One cell that has both is a sentence.
	if not attended or not course or attended == course then return nil end
	-- "Debar Status (CAT/FAT)" is not the FAT/CAT column.
	for key, index in columns do
		if key ~= "fat_cat" and index == columns.fat_cat then
			columns.fat_cat = nil
			break
		end
	end
	local usual = agrees(columns, FULL) or (#cells <= MIN_CELLS and agrees(columns, USUAL_SHORT))
	return { columns = if usual then nil else columns, width = #cells }
end

--- The columns of a course row with its detail link in cell `link`, nil when it is too short.
local function columns_for(layout: Layout, cells: { string }, link: number): Columns?
	local moved = layout.columns
	if not moved then
		if #cells < MIN_CELLS then return nil end
		-- The link follows the data, so cells after it do not count.
		local width = if link >= MIN_CELLS then link else #cells
		return if width > MIN_CELLS then FULL else USUAL_SHORT
	end
	local columns = if #cells + 1 == layout.width then without_fat_cat(moved) else moved
	for _, index in columns do
		if index > #cells then return nil end
	end
	return columns
end

--- The course id and type of a call as `processViewAttendanceDetail('sem','regno','course','type')`.
local function detail_args(onclick: string): (string?, string?)
	local args = html.js_call_args(onclick, "callStudentAttendanceDetailDisplay(")
		or html.js_call_args(onclick, "processViewAttendanceDetail(")
	if not args then
		-- VTOP has renamed it before: any call of four arguments.
		local open = onclick:find("(", 1, true)
		args = if open then html.js_call_args(onclick, onclick:sub(1, open)) else nil
	end
	if not args or #args < 4 or args[3] == "" or args[4] == "" then return nil, nil end
	return args[3], args[4]
end

--- The last cell with a detail link, with the course id and type the link names.
local function detail_link(cells: { string }): (number?, string, string)
	for i = #cells, 1, -1 do
		if not cells[i]:lower():find("onclick", 1, true) then continue end
		local markup = cells[i]:gsub("<!%-%-.-%-%->", "")
		for at, tag in markup:gmatch("()<(%a[%w:-]*)") do
			local element = html.find_first(markup:sub(tonumber(at) or 1), tostring(tag))
			local onclick = if element then element.attrs.onclick else nil
			if onclick then
				local id, kind = detail_args(onclick)
				if id and kind then return i, id, kind end
			end
		end
	end
	return nil, "", ""
end

local function parse(raw: string, args: { [string]: string }): AttendanceData
	local records: { AttendanceRecord } = json.decode("[]")
	local layout: Layout = { width = 0 }
	for _, row in html.rows_all(raw) do
		local cells = row.cells
		local link, course_id, course_type = detail_link(cells)
		if not link then
			layout = layout_of(cells) or layout
			continue
		end
		local columns = columns_for(layout, cells, link)
		if not columns then continue end
		local function field(key: string): string
			local index = columns[key]
			return if index then html.compact_text(cells[index] or "") else ""
		end
		table.insert(records, {
			serial = field("serial"),
			category = field("category"),
			course_name = field("course_name"),
			course_code = field("course_code"),
			course_type = course_type,
			faculty_detail = field("faculty_detail"),
			classes_attended = field("classes_attended"),
			total_classes = field("total_classes"),
			attendance_percentage = field("attendance_percentage"),
			attendence_fat_cat = if columns.fat_cat then field("fat_cat") else "-",
			debar_status = field("debar_status"),
			course_id = course_id,
		})
	end
	return { records = records, semester_id = args.semester or "", update_time = time.now_secs() }
end

-- Changes ---------------------------------------------------------------------------------------

local function classes(n: number, what: string): string
	return `{n} {if n == 1 then "class" else "classes"} {what}`
end

--- "Digital Image Processing (Lab)": attendance is per course and type.
local function subject(course: Course): string
	local name = text.collapse_ws(course.name)
	return `{if name == "" then course.code else name} ({if course.kind == "lab" then "Lab" else "Theory"})`
end

--- What moved, nil when nothing did. Falling below 75%, or further below, is urgent.
local function moved(was: Course, course: Course): ChangeDraft?
	local held, gained = course.total - was.total, course.attended - was.attended
	if course.total == 0 or (held == 0 and gained == 0 and course.percent == was.percent) then return nil end

	local now = if course.reported_percent then "now " .. attendance.percent_label(course.reported_percent) else nil
	local parts: { string } = {}
	local what = "Attendance posted"
	if held > 0 then
		-- More present than held means an earlier class was corrected too. Only the new ones count here.
		local present = math.clamp(gained, 0, held)
		if present > 0 then table.insert(parts, classes(present, "present")) end
		if held > present then table.insert(parts, classes(held - present, "absent")) end
	else
		-- VTOP posted or corrected a class it had already listed.
		what = "Attendance updated"
		table.insert(parts, `{course.attended} of {course.total} attended`)
	end
	if now then table.insert(parts, now) end

	local line, to = attendance.THRESHOLD, course.percent
	-- A course with no classes before has no figure to compare with.
	local from = if was.total > 0 then was.percent else nil
	local tone: "neutral" | "positive" | "warning" | "danger" = "positive"
	local label: string? = nil
	local urgent = false
	if to < line then
		label = `Below {line}%`
		urgent = from ~= nil and to < from
		tone = if urgent then "danger" else "warning"
		if from and from >= line then what = `Attendance below {line}%` end
	elseif from and from < line then
		what = `Attendance back at {line}%`
		label = `Back at {line}%`
	elseif from and to <= from then
		tone = if to < from then "warning" else "neutral"
	end
	local change: ChangeDraft = {
		kind = "attendance",
		title = subject(course),
		body = `{what} · {table.concat(parts, ", ")}`,
		course_key = course.key,
		urgent = urgent,
		delta = {
			before = if from then attendance.percent_label(from) else nil,
			after = attendance.percent_label(to),
			label = label,
			tone = tone,
		},
	}
	return change
end

local function diff(before: AttendanceData, after: AttendanceData): { ChangeDraft }
	local old: { [string]: Course } = {}
	for _, course in attendance.courses(before) do
		old[course.key] = course
	end
	local changes: { ChangeDraft } = json.decode("[]")
	for _, course in attendance.courses(after) do
		local was = old[course.key]
		if not was then continue end -- New to the list: nothing to compare.
		if course.debarred ~= was.debarred then
			local status = course.raw_debar_status
			local standing: ChangeDraft = {
				kind = "attendance",
				title = subject(course),
				body = (if course.debarred then "Debarred" else "No longer debarred")
					.. if status ~= "" then " · " .. status else "",
				course_key = course.key,
				urgent = course.debarred,
			}
			table.insert(changes, standing)
		end
		local change = moved(was, course)
		if change then table.insert(changes, change) end
	end
	return changes
end

return vtop_page({
	name = "attendance",
	title = "Attendance",
	version = 1,
	fetch = function(ctx: VtopReadCtx): string
		local semester = assert(ctx.semester, "Attendance requires a semester")
		return ctx:post("/vtop/processViewStudentAttendance", {
			{ "_csrf", ctx.csrf }, { "semesterSubId", semester }, { "authorizedID", ctx.regno },
		}).body
	end,
	parse = parse,
	is_empty = function(data: AttendanceData): boolean
		return #data.records == 0
	end,
	diff = diff,
})
