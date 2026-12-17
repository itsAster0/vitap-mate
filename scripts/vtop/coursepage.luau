--!strict

type Fields = { [string]: string }
type Courses = { courses: { Fields }, semester_id: string, update_time: number }
type Classes = { classes: { Fields }, semester_id: string, course_id: string, update_time: number }
type Lecture = { serial: string, date: string, day: string, topic: string, materials: { Fields } }
type Detail = {
	semester_id: string, class: Fields, course_id: string, all_materials_path: string, general_materials_path: string,
	syllabus_path: string, has_course_plan: boolean, lectures: { Lecture }, update_time: number,
}

local function trim(value: string): string
	return value:match("^%s*(.-)%s*$") or ""
end

local function semester(ctx: VtopReadCtx): string
	local id = trim(ctx.semester or "")
	assert(#id > 0 and #id <= 256, "Course page requires a semester")
	return id
end

local function plainId(raw: string): string
	local id = trim(raw)
	assert(#id <= 40 and id:match("^[%w_]+$"), "Invalid course page ID")
	return id
end

local function courses(raw: string, args: Fields): Courses
	local list: { Fields } = json.decode("[]")
	for _, select in html.find_all(raw, "select") do
		if select.attrs.id ~= "courseCode" then continue end
		for _, option in html.find_all(select.inner, "option") do
			local id = trim(option.attrs.value or "")
			if id == "" then continue end
			local label = html.word_text(option.inner)
			local parts = label:split(" - ")
			local course: Fields = { id = id, code = "", title = label, course_type = "" }
			if #parts >= 3 then
				course.code = parts[1]
				course.title = table.concat(parts, " - ", 2, #parts - 1)
				course.course_type = parts[#parts]
			end
			table.insert(list, course)
		end
		break
	end
	return { courses = list, semester_id = trim(args.semester), update_time = time.now_secs() }
end

type Row = { raw: string, cells: Fields }
local aliases: Fields = { ["class nbr"] = "class id", ["s.no"] = "sl.no" }
local function rows(src: string): { Row }
	local headers: { string } = {}
	local result: { Row } = {}
	for _, row in html.find_all(src, "tr") do
		if #headers == 0 then
			local first = html.rows_all("<tr>" .. row.inner .. "</tr>")[1]
			if not first then continue end
			for i, value in first.cells do
				local key = html.normalize_header(value)
				headers[i] = aliases[key] or key
			end
		else
			local values = html.find_all(row.inner, "td")
			if #values < #headers then continue end
			local cells: Fields = {}
			for i, key in headers do cells[key] = cells[key] or values[i].inner end
			table.insert(result, { raw = row.inner, cells = cells })
		end
	end
	return result
end

local function classInfo(cells: Fields, erp: string, id: string): Fields
	local faculty = html.word_text(cells.faculty or "")
	local parts = faculty:split(" - ")
	return {
		class_id = id, erp_id = erp, class_group = html.word_text(cells["class group"] or ""),
		course_code = html.word_text(cells["course code"] or ""), course_title = html.word_text(cells["course title"] or ""),
		course_type = html.word_text(cells["course type"] or ""), slot = html.word_text(cells.slot or ""),
		faculty = if #parts == 2 or #parts == 3 then trim(parts[2]) else faculty,
		faculty_school = if #parts == 3 then trim(parts[3]) else "",
	}
end

local function viewArgs(src: string): { string }?
	for _, tag in { "button", "a" } do
		for _, link in html.find_all(src, tag) do
			for _, attr in { "onclick", "href" } do
				local args = html.js_call_args(link.attrs[attr] or "", "processViewStudentCourseDetail")
				if args then return args end
			end
		end
	end
	return nil
end

local function classes(raw: string, args: Fields): Classes
	local list: { Fields } = json.decode("[]")
	for _, container in html.tables(raw) do
		local body = rows(container.inner)
		if not body[1] or not body[1].cells.faculty or not body[1].cells["class id"] then continue end
		for _, row in body do
			local view = viewArgs(row.raw)
			if view and #view == 3 then table.insert(list, classInfo(row.cells, view[2], view[3])) end
		end
		break
	end
	return { classes = list, semester_id = trim(args.semester), course_id = trim(args.course_id), update_time = time.now_secs() }
end

local function download(link: HtmlElement): string
	local args = html.js_call_args(link.attrs.href or "", "vtopDownload")
	return if args then args[1] or "" else ""
end

local function lecture(cells: Fields): Lecture?
	local serial = html.word_text(cells["sl.no"] or "")
	local dateCell = cells["lecture date"]
	if not dateCell or not serial:match("^%+?%d+$") or (tonumber(serial) or math.huge) > 4294967295 then return nil end
	local span = html.find_first(dateCell, "span")
	local date = html.word_text(if span then span.inner else dateCell)
	local parts = date:split("-")
	if #parts == 3 and #parts[3] == 4 then date = parts[3] .. "-" .. parts[2] .. "-" .. parts[1] end
	local materials: { Fields } = json.decode("[]")
	for _, link in html.find_all(cells["reference material"] or "", "a") do
		local path = download(link)
		if path ~= "" then materials[#materials + 1] = { label = html.word_text(link.inner), path = path } end
	end
	return {
		serial = serial, date = date, day = html.word_text(cells["lecture day"] or ""),
		topic = html.word_text(cells["lecture topic"]), materials = materials,
	}
end

local function detail(raw: string, args: Fields): Detail
	local inputs: Fields = {}
	for _, input in html.find_all(raw, "input") do
		local id = input.attrs.id
		if id then inputs[id] = inputs[id] or trim(input.attrs.value or "") end
	end
	local info: Fields? = nil
	local lectures: { Lecture } = json.decode("[]")
	for _, container in html.tables(raw) do
		for _, row in rows(container.inner) do
			local cells = row.cells
			if not info and cells["class id"] and cells.faculty then info = cells end
			if cells["lecture topic"] then
				local item = lecture(cells)
				if item then table.insert(lectures, item) end
			end
		end
	end
	local data: Detail = {
		semester_id = trim(args.semester), class = classInfo(info or {}, trim(args.erp_id), inputs.classId or ""),
		course_id = inputs.courseId or "", all_materials_path = "", general_materials_path = "",
		syllabus_path = "", has_course_plan = false, lectures = lectures, update_time = time.now_secs(),
	}
	for _, link in html.find_all(raw, "a") do
		local label = html.word_text(link.inner):lower()
		local path = download(link)
		if label == "download course plan" then data.has_course_plan = true end
		if label == "download all materials" and data.all_materials_path == "" then data.all_materials_path = path end
		if label == "download general materials" and data.general_materials_path == "" then data.general_materials_path = path end
		if data.syllabus_path == "" and path:match("^courseSyllabusDownload/") then data.syllabus_path = path end
	end
	return data
end

local function files(before: Detail, after: Detail): { ChangeDraft }
	local seen: { [string]: boolean } = {}
	for _, item in before.lectures do
		for _, m in item.materials do seen[trim(m.path)] = true end
	end
	local added: { string } = {}
	for _, item in after.lectures do
		for _, m in item.materials do
			local path = trim(m.path)
			if path == "" or seen[path] then continue end
			seen[path] = true
			local topic = trim(item.topic)
			table.insert(added, if topic ~= "" then topic else trim(m.label))
		end
	end
	local n = #added
	if n == 0 then return json.decode("[]") end
	local shown = table.concat(added, ", ", 1, math.min(3, n)) .. (if n > 3 then ", …" else "")
	local class = after.class
	local code = trim(class.course_code)
	local name = text.collapse_ws(class.course_title)
	local kind = trim(class.course_type):upper()
	local suffix = if kind == "EPJ" or kind == "PJT" or kind:find("PROJECT") then "project"
		elseif kind == "LO" or kind:match("LA$") or kind:find("LAB") then "lab" else "theory"
	local what = if n == 1 then "New file" else tostring(n) .. " new files"
	return { {
		kind = "files", title = if name == "" or name:upper() == code:upper() then code else name,
		body = if shown == "" then what else what .. " · " .. shown, course_key = code .. "." .. suffix,
		delta = { after = if n == 1 then "+1 file" else "+" .. tostring(n) .. " files", tone = "positive" },
	} }
end

return {
	course_page_courses = vtop_page({
		name = "course_page_courses", title = "Courses", version = 1,
		fetch = function(ctx: VtopReadCtx): string
			return ctx:post("/vtop/getCourseForCoursePage", {
				{ "_csrf", ctx.csrf }, { "paramReturnId", "getCourseForCoursePage" },
				{ "semSubId", semester(ctx) }, { "authorizedID", ctx.regno },
			}).body
		end,
		parse = courses,
		is_empty = function(data: Courses): boolean return #data.courses == 0 end,
	}),
	course_page_classes = vtop_page({
		name = "course_page_classes", title = "Classes", args = { "course_id" }, version = 1,
		fetch = function(ctx: VtopReadCtx): string
			return ctx:post("/vtop/getSlotIdForCoursePage", {
				{ "_csrf", ctx.csrf }, { "classId", plainId(ctx.args.course_id) }, { "praType", "source" },
				{ "paramReturnId", "getSlotIdForCoursePage" }, { "semSubId", semester(ctx) }, { "authorizedID", ctx.regno },
			}).body
		end,
		parse = classes,
		is_empty = function(data: Classes): boolean return #data.classes == 0 end,
	}),
	course_page_detail = vtop_page({
		name = "course_page_detail", title = "Course materials", args = { "erp_id", "class_id" }, version = 1,
		fetch = function(ctx: VtopReadCtx): string
			return ctx:post("/vtop/processViewStudentCourseDetail", {
				{ "_csrf", ctx.csrf }, { "semSubId", semester(ctx) }, { "erpId", plainId(ctx.args.erp_id) },
				{ "classId", plainId(ctx.args.class_id) }, { "authorizedID", ctx.regno },
			}).body
		end,
		parse = detail,
		is_empty = function(data: Detail): boolean return #data.lectures == 0 and data.class.course_code == "" end,
		diff = files,
	}),
}
