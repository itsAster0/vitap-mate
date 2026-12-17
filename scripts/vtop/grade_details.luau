--!strict

type Columns = { [string]: number }
type Mark = { [string]: string }
type GradeRange = { grade: string, range: string }
type GradeDetails = {
	semester_id: string, course_id: string, class_number: string, class_course_type: string,
	grand_total: string, marks: { Mark }, grade_ranges: { GradeRange }, update_time: number,
}

local grades = { "S", "A", "B", "C", "D", "E", "F" }
local defaults: Columns = {
	serial = 1, mark_title = 2, max_mark = 3, weightage = 4, status = 5, scored_mark = 6, weightage_mark = 7,
}

local function markColumns(h: { string }): Columns?
	local title = html.find_header(h, { "mark title", "marks title", "title", "component" }, { "mark title", "marks title" })
	if not title then return nil end
	local max = html.find_header(h, { "max. mark", "max mark", "max. marks", "max marks", "maximum mark", "maximum marks", "max" }, { "max" })
	local weight = html.find_header(h, { "weightage %", "weightage%", "weightage percentage", "weightage" }, { "weightage %", "weightage%", "weightage pct" })
	if not weight then
		for i, header in h do
			if header:find("weightage") and not header:find("mark") then
				weight = i
				break
			end
		end
	end
	local status = html.find_header(h, { "status" }, { "status" })
	local score = html.find_header(h, { "scored mark", "scored marks", "marks scored", "mark scored", "scored" }, { "scored" })
	local weighted = html.find_header(h, { "weightage mark", "weightage marks", "weighted mark", "weighted marks" }, { "weightage mark", "weightage marks", "weighted mark" })
	if not (max or weight or status or score or weighted) then return nil end
	return {
		serial = html.find_header(h, { "sl.no", "sl. no", "sl no", "s.no", "s no", "sno", "serial", "#" }, { "sl.no", "sl no", "serial" }) or defaults.serial,
		mark_title = title, max_mark = max or defaults.max_mark, weightage = weight or defaults.weightage,
		status = status or defaults.status, scored_mark = score or defaults.scored_mark,
		weightage_mark = weighted or defaults.weightage_mark,
	}
end

local function clean(cell: string): string
	local value = html.word_text(cell):gsub("#", "")
	return value:match("^%s*(.-)%s*$") or ""
end

local function ranges(src: string): { GradeRange }
	local columns: Columns? = nil
	for _, row in html.rows_all(src) do
		if #row.cells < 6 then continue end
		local headers: Columns = {}
		local count = 0
		local values: { string } = {}
		for index, cell in row.cells do
			local header = html.normalize_header(cell)
			for _, grade in grades do
				local g = grade:lower()
				if not headers[grade] and (header == g or header == "grade " .. g or header == g .. " grade") then
					headers[grade] = index
					count += 1
				end
			end
			values[index] = clean(cell)
		end
		if count >= 6 then
			columns = headers
			continue
		end
		if row.is_th_only then continue end

		local function collect(start: number, named: Columns?): { GradeRange }
			local found: { GradeRange } = {}
			for i, grade in grades do
				local index = if named then named[grade] else start + i - 1
				local value = values[index]
				if value and value:find("[<>]") then table.insert(found, { grade = grade, range = value }) end
			end
			return found
		end
		if columns then
			local found = collect(1, columns)
			if #found >= 6 then return found end
		end
		-- Prefer all seven grades, then the classic four prefix cells if S is missing.
		local partial: { GradeRange }? = nil
		for i, value in values do
			if not value:find("[<>]") then continue end
			local found = collect(i, nil)
			if #found == 7 then return found end
			if #found == 6 and not partial then partial = found end
		end
		if #values >= 11 then
			local found = collect(5, nil)
			if #found >= 6 then return found end
		end
		if partial then return partial end
	end
	for _, row in html.find_all(src, "tr") do
		local found: { GradeRange } = {}
		for _, span in html.find_all(row.inner, "span") do
			local value = clean(span.inner)
			if value:find("[<>]") then
				table.insert(found, { grade = grades[#found + 1], range = value })
				if #found == 7 then return found end
			end
		end
	end
	return json.decode("[]")
end

local function classMarks(src: string, marks: { Mark }): string
	local total = ""
	local cols: Columns? = nil
	-- rows_all retains the column order in mixed th/td headers. The element
	-- scan also gives us outputs and the distinct th totals in those rows.
	local rows = html.rows_all(src)
	for n, row in html.find_all(src, "tr") do
		local headers: { string } = {}
		if rows[n] then
			for i, cell in rows[n].cells do headers[i] = html.normalize_header(cell) end
		end
		local detected = markColumns(headers)
		if detected then
			cols = detected
			continue
		end
		local cells: { string } = {}
		for i, td in html.find_all(row.inner, "td") do cells[i] = td.inner end
		local ths = html.find_all(row.inner, "th")
		local outputs = html.find_all(row.inner, "output")
		if #outputs >= 7 or (#outputs == 0 and #ths == 0 and #cells >= 7) then
			if #outputs >= 7 and (not cols or #cells <= #outputs) then
				cells = {}
				for i, output in outputs do cells[i] = output.inner end
			end
			local mark: Mark = {}
			for key, index in cols or defaults do mark[key] = html.word_text(cells[index] or "") end
			local serial = tonumber(mark.serial:match("^%+?%d+$") or "")
			if #outputs >= 7 or (serial and serial <= 4294967295 and mark.mark_title ~= "") then
				table.insert(marks, mark)
				continue
			end
		end
		if #ths > 0 and #cells > 0 then
			for _, th in ths do
				if th.inner:find("Total") or html.word_text(th.inner):find("Total") then
					total = html.word_text(ths[#ths].inner)
					break
				end
			end
		elseif #outputs == 0 and #cells >= 2 then
			local last = html.word_text(cells[#cells])
			for i = 1, #cells - 1 do
				if (headers[i] == "total" or headers[i] == "grand total") and tonumber(last) then total = last end
			end
		end
	end
	return total
end

local function heading(cell: string, label: string): string
	local tail = html.word_text(cell):match(label .. "(.*)") or ""
	return tail:gsub(":", ""):match("^%s*(.-)%s*$") or ""
end

local function required(value: string): string
	local trimmed = value:match("^%s*(.-)%s*$") or ""
	assert(#trimmed > 0 and #trimmed <= 256, "Invalid page argument")
	return trimmed
end

local function parse(raw: string, args: { [string]: string }): GradeDetails
	local marks: { Mark } = json.decode("[]")
	local distribution: { GradeRange } = json.decode("[]")
	local numbers: { string }, kinds: { string }, totals: { string } = {}, {}, {}
	local classes: { { kind: string, first: number, last: number } } = {}
	for _, container in html.tables(raw) do
		local src = container.inner
		if #distribution == 0 and src:find("Range of Grades") then distribution = ranges(src) end
		if not src:find("Class Number") then continue end
		local ths = html.find_all(src, "th")
		if #ths < 2 or not html.word_text(ths[1].inner):find("Class Number") then continue end
		local number = heading(ths[1].inner, "Class Number")
		local kind = heading(ths[2].inner, "Course Type")
		local first = #marks + 1
		local total = classMarks(src, marks)
		table.insert(classes, { kind = kind, first = first, last = #marks })
		if number ~= "" then table.insert(numbers, number) end
		if kind ~= "" then table.insert(kinds, kind) end
		if total ~= "" then table.insert(totals, total) end
	end
	if #classes > 1 then
		for _, class in classes do
			if class.kind == "" then continue end
			for i = class.first, class.last do marks[i].mark_title = class.kind .. " • " .. marks[i].mark_title end
		end
	end
	return {
		semester_id = required(args.semester), course_id = required(args.course_id), update_time = time.now_secs(),
		class_number = table.concat(numbers, " | "), class_course_type = table.concat(kinds, " | "),
		grand_total = table.concat(totals, " | "), marks = marks, grade_ranges = distribution,
	}
end

return vtop_page({
	name = "grade_details",
	title = "Grade details",
	args = { "course_id" },
	version = 1,
	fetch = function(ctx: VtopReadCtx): string
		local semester = required(ctx.semester or "")
		return ctx:post("/vtop/examinations/examGradeView/getGradeViewDetails", {
			{ "authorizedID", ctx.regno }, { "x", "codex" }, { "semesterSubId", semester },
			{ "courseId", required(ctx.args.course_id) }, { "_csrf", ctx.csrf },
		}).body
	end,
	parse = parse,
	is_empty = function(data: GradeDetails): boolean
		return #data.marks == 0 and #data.grade_ranges == 0
	end,
})
