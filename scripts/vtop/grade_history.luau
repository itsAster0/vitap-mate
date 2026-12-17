--!strict
-- Tables can move, and a detailsView row need not follow its course.
type Fields = { [string]: string }
type Record = {
	serial: string, course_code: string, course_title: string, course_type: string, credits: string,
	grade: string, exam_month: string, result_declared: string, course_distribution: string, attempts: { Fields },
}
type GradeHistoryData = { student: Fields, records: { Record }, cgpa: Fields, update_time: number }
type Field = { key: string, exact: { string }, contains: { string } }
type Columns = { [string]: number }
type Layout = { fields: { Field }, columns: Columns }

local function field(key: string, exact: { string }, contains: { string }?): Field
	return { key = key, exact = exact, contains = contains or exact }
end

local STUDENT = {
	field("reg_no", { "reg.no", "reg. no", "reg no" }, { "reg.no", "reg. no", "reg no", "register n", "registration n" }),
	field("name", { "name", "student name" }, { "student name", "name of" }),
	field("programme_branch", { "programme / branch", "programme/branch", "programme", "branch" }, { "branch", "program" }),
	field("programme_mode", { "mode", "programme mode", "program mode" }, { "mode" }),
	field("study_system", { "system", "study system" }, { "system" }),
	field("gender", { "gender", "sex" }, { "gender" }),
	field("year_joined", { "year joined" }, { "joined", "joining" }),
	field("edu_status", { "status", "edu. status", "edu status" }, { "status" }),
	field("school", { "school" }), field("campus", { "campus" }),
}
local ATTEMPT = {
	field("course_code", { "course code" }),
	field("course_title", { "course title" }, { "title", "course name" }),
	field("course_type", { "course type" }, { "type" }),
	field("credits", { "credits" }, { "credit" }),
	field("grade", { "grade" }, { "letter grade", "final grade", "grade obtained" }),
	field("exam_month", { "exam month" }, { "month" }),
	field("result_declared", { "result declared", "result declared on" }, { "result" }),
}
local COURSE = table.clone(ATTEMPT)
table.insert(COURSE, 1, field("serial", { "sl.no", "sl. no", "sl no", "s.no", "s. no", "s no", "#" }, { "serial", "sl.no", "sl. no" }))
table.insert(COURSE, field("course_distribution", { "course distribution" }, { "distribution" }))
local CGPA = {
	field("credits_registered", { "credits registered" }), field("credits_earned", { "credits earned" }),
	field("cgpa", { "cgpa" }),
}
for _, g in { "s", "a", "b", "c", "d", "e", "f", "n" } do
	table.insert(CGPA, field(g .. "_grades", { g, g .. " grade", g .. " grades" }, {}))
end

local function positional(fields: { Field }, width: number): Layout
	local columns: Columns = {}
	for i, f in fields do if i <= width then columns[f.key] = i end end
	return { fields = fields, columns = columns }
end

local function labelled(cells: { string }, fields: { Field }): Layout?
	if #cells < 2 then return nil end
	local headers: { string } = {}
	for i, cell in cells do headers[i] = html.normalize_header(cell) end
	local c: Columns = {}
	local count, moved = 0, false
	-- First reserve exact matches, so e.g. "Programme Mode" cannot claim "Programme".
	for _, exact in { true, false } do
		for i, f in fields do
			if c[f.key] then continue end
			local column = if exact then html.find_header(headers, f.exact) else html.find_header(headers, {}, f.contains)
			if column then
				c[f.key] = column
				headers[column] = ""
				count += 1
				if column ~= i then moved = true end
			end
		end
	end
	if fields == COURSE then
		if not (c.course_code and c.grade and (c.credits or c.exam_month)) then return nil end
	elseif fields == ATTEMPT then
		if not (c.course_code and c.grade) then return nil end
	elseif fields == STUDENT then
		if not (c.reg_no and (c.programme_branch or c.school or c.campus)) then return nil end
	elseif count < 2 or not (c.credits_registered or c.cgpa) then
		return nil
	end
	return if moved then { fields = fields, columns = c } else positional(fields, #cells)
end

local function read(cells: { string }, layout: Layout): Fields?
	local data: Fields = {}
	for _, f in layout.fields do
		local i = layout.columns[f.key]
		if i and i > #cells then return nil end
		data[f.key] = if i then html.word_text(cells[i]) else ""
	end
	return data
end

local function attempts(cells: { string }): { Fields }
	local out: { Fields } = json.decode("[]")
	for _, cell in cells do
		for _, t in html.tables(cell) do
			local layout: Layout? = nil
			local fallback = positional(ATTEMPT, #ATTEMPT)
			for _, row in html.rows_all(t.inner) do
				if not layout then
					layout = labelled(row.cells, ATTEMPT)
					if layout then continue end
				end
				if row.is_th_only then continue end
				local a = read(row.cells, layout or fallback)
				if a and a.course_code:find("%a") and a.course_code:find("%d") then table.insert(out, a) end
			end
		end
	end
	return out
end

local function parse(raw: string): GradeHistoryData
	local student: Fields? = nil
	local cgpa: Fields? = nil
	local records: { Record } = json.decode("[]")
	local detached: { [string]: { Fields } } = {}
	local function add(row: HtmlRow, layout: Layout)
		local code = (row.attrs.id or ""):match("^detailsView_(.*)$")
		if layout.fields == COURSE and code then
			local last = records[#records]
			local list = attempts(row.cells)
			if last and last.course_code == code then last.attempts = list else detached[code] = list end
			return
		end
		if row.is_th_only then return end
		local f = read(row.cells, layout)
		if not f then return end
		if layout.fields == STUDENT then
			if not student and #f.reg_no > 4 and f.reg_no:find("%d") then student = f end
		elseif layout.fields == CGPA then
			if not cgpa and not (f.credits_registered .. f.credits_earned):find("%a")
				and (f.credits_registered .. f.credits_earned .. f.cgpa):find("%d") then
				cgpa = f
			end
		elseif f.serial:match("^%+?%d+$") and (tonumber(f.serial) or math.huge) <= 4294967295 and f.course_code:find("%a") then
			table.insert(records, {
				serial = f.serial, course_code = f.course_code, course_title = f.course_title, course_type = f.course_type,
				credits = f.credits, grade = f.grade, exam_month = f.exam_month, result_declared = f.result_declared,
				course_distribution = f.course_distribution, attempts = json.decode("[]"),
			})
		end
	end
	local unlabelled: { HtmlElement } = {}
	for _, t in html.tables(raw) do
		local layout: Layout? = nil
		for _, row in html.rows_all(t.inner) do
			if layout then
				add(row, layout)
			else
				if #records == 0 then layout = labelled(row.cells, COURSE) end
				if not layout and not student then layout = labelled(row.cells, STUDENT) end
				if not layout and not cgpa then layout = labelled(row.cells, CGPA) end
			end
		end
		if not layout then table.insert(unlabelled, t) end
		if student and cgpa and #records > 0 then break end
	end
	for _, t in unlabelled do
		local function fallback(fields: { Field })
			local layout = positional(fields, #fields)
			for _, row in html.rows_all(t.inner) do add(row, layout) end
		end
		if (" " .. text.collapse_ws(t.attrs.class or "") .. " "):find(" customTable ", 1, true) then
			if not student then fallback(STUDENT) end
			if #records == 0 then fallback(COURSE) end
		end
		if not cgpa then
			local label = html.word_text(t.inner):lower()
			if label:find("cgpa") or label:find("credits registered") then fallback(CGPA) end
		end
	end
	for _, r in records do
		if detached[r.course_code] then
			r.attempts = detached[r.course_code]
			detached[r.course_code] = nil
		end
	end
	return {
		student = student or assert(read({}, positional(STUDENT, 0))), records = records,
		cgpa = cgpa or assert(read({}, positional(CGPA, 0))), update_time = time.now_secs(),
	}
end

return vtop_page({
	name = "grade_history", title = "Grade history", version = 1, any_semester = true,
	fetch = function(ctx: VtopReadCtx): string
		return ctx:post("/vtop/examinations/examGradeView/StudentGradeHistory", {
			{ "verifyMenu", true }, { "authorizedID", ctx.regno }, { "_csrf", ctx.csrf },
			{ "nocache", "@(new Date().getTime())" },
		}).body
	end,
	parse = parse,
	is_empty = function(data: GradeHistoryData): boolean return #data.records == 0 and data.student.reg_no == "" end,
	-- changes_diff::detect only publishes grades from the semester view.
	diff = function(_before: GradeHistoryData, _after: GradeHistoryData): { ChangeDraft }
		return json.decode("[]")
	end,
})
