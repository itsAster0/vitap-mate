--!strict

type Columns = { [string]: number }
type Fields = { [string]: string }
type Course = {
	serial: string, coursecode: string, coursetitle: string, coursetype: string,
	faculity: string, slot: string, marks: { Fields },
}
type MarksData = { records: { Course }, semester_id: string, update_time: number }

local courseDefaults = { serial = 1, coursecode = 3, coursetitle = 4, coursetype = 5, faculity = 7, slot = 8 }
local markDefaults = {
	serial = 1, markstitle = 2, maxmarks = 3, weightage = 4,
	status = 5, scoredmark = 6, weightagemark = 7, remark = 8,
}

local function columns(cells: { string }, nested: boolean): Columns?
	local headers: { string } = {}
	for i, cell in cells do
		headers[i] = html.normalize_header(cell)
	end
	local found: Columns = {}
	local used: { [number]: boolean } = {}
	local function find(key: string, exact: { string }, contains: { string })
		local index = html.find_header(headers, exact, contains)
		if index then
			found[key] = index
			used[index] = true
		end
	end
	if nested then
		find("markstitle", { "mark title", "marks title", "title" }, { "mark title", "marks title" })
		if not found.markstitle then return nil end
		find("maxmarks", { "max. mark", "max mark", "max. marks", "max marks", "maximum mark", "maximum marks", "max" }, { "max" })
		find("weightage", { "weightage %", "weightage%", "weightage percentage", "weightage" }, { "weightage %", "weightage%", "weightage pct" })
		if not found.weightage then
			for i, header in headers do
				if header:find("weightage") and not header:find("mark") then
					found.weightage = i
					used[i] = true
					break
				end
			end
		end
		find("status", { "status" }, { "status" })
		find("scoredmark", { "scored mark", "scored marks", "marks scored", "mark scored", "scored" }, { "scored" })
		find("weightagemark", { "weightage mark", "weightage marks", "weighted mark", "weighted marks" }, { "weightage mark", "weightage marks", "weighted mark" })
		if not (found.maxmarks or found.weightage or found.status or found.scoredmark or found.weightagemark) then return nil end
		find("remark", { "remark", "remarks" }, { "remark" })
	else
		find("coursecode", { "course code" }, { "course code" })
		find("coursetitle", { "course title", "course name" }, { "course title", "course name" })
		if not (found.coursecode and found.coursetitle) then return nil end
		find("coursetype", { "course type" }, { "course type" })
		find("faculity", { "faculty", "faculty detail", "faculty name", "faculity" }, { "faculty", "faculity" })
		find("slot", { "slot" }, { "slot" })
	end
	find("serial", { "sl.no", "sl. no", "sl no", "s.no", "s no", "sno", "serial", "#" }, { "sl.no", "sl no", "serial" })
	-- Only use a missing column's old position if a named column hasn't taken it.
	local defaults: Columns = if nested then markDefaults else courseDefaults
	for key, index in defaults do
		if not found[key] then
			found[key] = if key == "serial" or not used[index] then index else 0
		end
	end
	return found
end

local function fields(row: HtmlRow, cols: Columns, nested: boolean): Fields?
	if row.is_th_only or #row.cells < (if nested then 3 else 4) then return nil end
	for class in (row.attrs.class or ""):gmatch("%S+") do
		if class == "tableHeader" or (nested and class == "tableHeader-level1") then return nil end
	end
	local data: Fields = {}
	for key, index in cols do
		data[key] = html.compact_text(row.cells[index] or "")
	end
	if not data.serial:match("^%+?%d+$") or (tonumber(data.serial) or math.huge) > 4294967295 then return nil end
	return data
end

-- Compare digit runs as unsigned integers, including ones beyond Luau's exact numeric range.
local function naturalKey(value: string): string
	local key = value:lower():gsub("%d+", function(run: string)
		local digits = run:gsub("^0+", "")
		if #digits > 20 or (#digits == 20 and digits > "18446744073709551615") then
			digits = "18446744073709551615"
		end
		return "\0" .. string.rep("0", 20 - #digits) .. digits
	end)
	return key
end

local function sortMarks(marks: { Fields })
	local keys: { [Fields]: { string } } = {}
	local order: { [Fields]: number } = {}
	for i, mark in marks do
		keys[mark] = { naturalKey(mark.markstitle), naturalKey(mark.maxmarks), naturalKey(mark.weightage),
			mark.scoredmark, mark.status, mark.remark }
		order[mark] = i
	end
	table.sort(marks, function(a: Fields, b: Fields)
		for i, key in keys[a] do
			local other = keys[b][i]
			if key ~= other then return key < other end
		end
		return order[a] < order[b]
	end)
	for i, mark in marks do
		mark.serial = tostring(i)
	end
end

local function appendMarks(container: string, marks: { Fields })
	local cols: Columns = markDefaults
	for _, row in html.rows_all(container) do
		local header = columns(row.cells, true)
		if header then
			cols = header
		else
			local mark = fields(row, cols, true)
			if mark and mark.markstitle ~= "" then table.insert(marks, mark) end
		end
	end
end

local function course(data: Fields): Course
	return {
		serial = data.serial or "", coursecode = data.coursecode or "", coursetitle = data.coursetitle or "",
		coursetype = data.coursetype or "", faculity = data.faculity or "", slot = data.slot or "",
		marks = json.decode("[]"),
	}
end

local function parse(raw: string, args: { [string]: string }): MarksData
	local records: { Course } = json.decode("[]")
	local cols: Columns = courseDefaults
	for _, row in html.rows_all(raw) do
		local nested: string? = nil
		for _, cell in row.cells do
			if html.find_first(cell, "table") then
				nested = cell
				break
			end
		end
		if nested then
			if #records == 0 then table.insert(records, course({})) end
			appendMarks(nested, records[#records].marks)
			continue
		end
		local header = columns(row.cells, false)
		if header then
			cols = header
		else
			local data = fields(row, cols, false)
			if data and (data.coursecode ~= "" or data.coursetitle ~= "") then
				table.insert(records, course(data))
			end
		end
	end
	for _, record in records do sortMarks(record.marks) end
	return { records = records, semester_id = args.semester or "", update_time = time.now_secs() }
end

return vtop_page({
	name = "marks",
	title = "Marks",
	version = 1,
	fetch = function(ctx: VtopReadCtx): string
		local semester = assert(ctx.semester, "Marks requires a semester")
		return ctx:post("/vtop/examinations/doStudentMarkView", {
			{ "authorizedID", ctx.regno }, { "semesterSubId", semester }, { "_csrf", ctx.csrf },
		}, { multipart = true }).body
	end,
	parse = parse,
	is_empty = function(data: MarksData): boolean
		return #data.records == 0
	end,
})
