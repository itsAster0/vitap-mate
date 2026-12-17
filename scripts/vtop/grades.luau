--!strict
type Course = { [string]: string }
type GradeViewData = {
	courses: { Course }, semesters: { { id: string, name: string } }, semester_id: string, update_time: number,
}
type Columns = { [string]: number }
local gpa: { grade_points: (string) -> number? } = import("shared/gpa")
local schedule: { course_key: (string, string) -> string } = import("shared/timetable")
local DEFAULT: Columns = {
	serial = 1, course_code = 2, course_title = 3, course_type = 4, grading_type = 5, grand_total = 6, grade = 7,
}

local function header(cells: { string }): Columns?
	local h: { string } = {}
	for i, cell in cells do h[i] = html.normalize_header(cell) end
	local code = html.find_header(h, { "course code" }, { "course code" })
	if not code then return nil end
	local title = html.find_header(h, { "course title", "course name" }, { "course title", "course name" })
	local grade = html.find_header(h, { "grade", "final grade", "grade obtained" })
	if not grade then
		for i, label in h do
			if label:find("grade") and not label:find("view") and not label:find("detail") then
				grade = i
				break
			end
		end
	end
	if not title and not grade then return nil end
	return {
		serial = html.find_header(h, { "sl.no", "sl. no", "sl no", "s.no", "s no", "sno", "serial", "#" },
			{ "sl.no", "sl no", "serial" }) or DEFAULT.serial,
		course_code = code, course_title = title or DEFAULT.course_title,
		course_type = html.find_header(h, { "course type" }, { "course type" }) or DEFAULT.course_type,
		grading_type = html.find_header(h, { "grading type", "grading" }, { "grading" }) or DEFAULT.grading_type,
		grand_total = html.find_header(h, { "grand total", "total", "total marks" }, { "grand total", "total" }) or DEFAULT.grand_total,
		grade = grade or DEFAULT.grade,
	}
end

local function course_id(cells: { string }): string?
	for _, cell in cells do
		if not cell:find("getGradeViewDetails", 1, true) then continue end
		for at, tag in cell:gmatch("()<(%a+)%f[%A]") do
			local name = tostring(tag):lower()
			if name ~= "button" and name ~= "a" then continue end
			local element = html.find_first(cell:sub(tonumber(at) or 1), name)
			if not element then continue end
			for _, attr in { "onclick", "href" } do
				local args = html.js_call_args(element.attrs[attr] or "", "getGradeViewDetails")
				if args then return args[1] or "" end
			end
		end
	end
	return nil
end

local function parse(raw: string, args: { [string]: string }): GradeViewData
	local semesters: { { id: string, name: string } } = json.decode("[]")
	for _, picker in html.find_all(raw, "select") do
		if picker.attrs.id ~= "semesterSubId" and picker.attrs.name ~= "semesterSubId" then continue end
		for _, option in html.find_all(picker.inner, "option") do
			local id = (option.attrs.value or ""):match("^%s*(.-)%s*$") or ""
			if id ~= "" then table.insert(semesters, { id = id, name = html.word_text(option.inner) }) end
		end
		break
	end
	local courses: { Course } = json.decode("[]")
	local columns = DEFAULT
	for _, row in html.rows_all(raw) do
		if #row.cells == 0 then continue end
		local detected = header(row.cells)
		if detected then
			columns = detected
		elseif not row.is_th_only and #row.cells >= 7 then
			local id = course_id(row.cells)
			if not id then continue end
			local c: Course = { course_id = id }
			for key, index in columns do c[key] = html.word_text(row.cells[index] or "") end
			if c.serial:match("^%+?%d+$") and (tonumber(c.serial) or math.huge) <= 4294967295 then
				table.insert(courses, c)
			end
		end
	end
	return { courses = courses, semesters = semesters, semester_id = args.semester or "", update_time = time.now_secs() }
end

local function tidy(raw: string): string
	return text.collapse_ws(raw):upper()
end

local function diff(before: GradeViewData, after: GradeViewData): { ChangeDraft }
	local old: { [string]: string } = {}
	for _, c in before.courses do old[tidy(c.course_id)] = tidy(c.grade) end
	local out: { ChangeDraft } = json.decode("[]")
	for _, c in after.courses do
		local grade, was = tidy(c.grade), old[tidy(c.course_id)]
		if grade == "" or grade == "-" or grade == was then continue end
		local failing = grade == "F" or grade == "N"
		local delta: ChangeDelta = { after = grade, tone = "positive" }
		local body = "Grade published · " .. grade
		if was and was ~= "" and was ~= "-" then
			local a, b = gpa.grade_points(was), gpa.grade_points(grade)
			delta.before = was
			delta.tone = if not a or not b or a == b then "neutral" elseif b < a then "warning" else "positive"
			body = `Grade changed · {was} → {grade}`
		end
		if failing then delta.tone = "danger" end
		local title = text.collapse_ws(c.course_title)
		local change: ChangeDraft = {
			kind = "grades", title = if title == "" then text.collapse_ws(c.course_code) else title,
			body = body, course_key = schedule.course_key(c.course_code, c.course_type), urgent = failing, delta = delta,
		}
		table.insert(out, change)
	end
	return out
end

return vtop_page({
	name = "grades", title = "Grades", version = 1,
	fetch = function(ctx: VtopReadCtx): string
		local semester = assert(ctx.semester, "Grades requires a semester")
		return ctx:post("/vtop/examinations/examGradeView/doStudentGradeView", {
			{ "authorizedID", ctx.regno }, { "semesterSubId", semester }, { "_csrf", ctx.csrf },
		}, { multipart = true }).body
	end,
	parse = parse,
	is_empty = function(data: GradeViewData): boolean return #data.courses == 0 and #data.semesters == 0 end,
	diff = diff,
})
