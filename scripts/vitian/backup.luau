--!strict

-- The host supplies applNo when it signs each request. VitianCtx has no saved
-- VTOP page, so these are the fresh-page mappings (existing = None).
type Row = { [string]: any }
type Fields = { [string]: string }
type Page = { [string]: any }
local null = json.decode("null")

local function scalar(value: any): string
	if value == nil or value == null then return "" end
	assert(type(value) ~= "table", "Expected a scalar")
	return text.collapse_ws(tostring(value))
end

local function rows(value: any): { Row }
	if value == nil or value == null then return {} end
	assert(type(value) == "table", "Expected a list")
	return value
end

-- The host's JSON object keys are sorted. Luau's hash traversal is not.
local function groups(response: Row): { string }
	local names: { string } = {}
	for key, value in response do
		if type(value) == "table" and #value > 0 then table.insert(names, key) end
	end
	table.sort(names)
	return names
end

local types: Fields = {
	ETH = "Embedded Theory", ELA = "Embedded Lab", EPJ = "Embedded Project",
	TH = "Theory Only", LO = "Lab Only", SS = "Soft Skill",
}
local function fullType(code: string): string
	return types[code] or code
end

local function shortNumber(value: any, fallback: string): string
	local raw = scalar(value)
	local n = tonumber(raw)
	return if n then tostring(n) elseif raw == "" then fallback else raw
end

local function dash(value: any): string
	local s = scalar(value)
	return if s == "" then "-" else s
end

local function minutes(value: string): number?
	local h, m, suffix = value:upper():match("^%s*(%d+):(%d+)%s*(%a*)%s*$")
	local hour, minute = tonumber(h), tonumber(m)
	if not hour or not minute or minute >= 60 then return nil end
	if suffix == "PM" or suffix == "AM" then
		if hour < 1 or hour > 12 then return nil end
		hour = hour % 12 + (if suffix == "PM" then 12 else 0)
	elseif suffix ~= "" or hour >= 24 then
		return nil
	end
	return hour * 60 + minute
end

local function clock(n: number): string
	return string.format("%02d:%02d", math.floor(n / 60), n % 60)
end

local days: { [string]: number } = {}
for i, day in { "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY", "SATURDAY", "SUNDAY" } do
	days[day] = i
	days[day:sub(1, 3)] = i
end

local function location(raw: string): (string, string)
	local block, room = raw:match("^(.*) %- (.*)$")
	if not block then block, room = raw:match("^(.*)%-(.*)$") end
	return scalar(block), scalar(room or raw)
end

local function registered(ctx: VitianCtx): ({ Row }, { [string]: Row })
	local list: { Row } = {}
	local byClass: { [string]: Row } = {}
	for _, course in rows(ctx:call("studentRegisteredCourse").coursePage) do
		if scalar(course.semesterSubId) ~= ctx.semester then continue end
		local id = scalar(course.classId)
		byClass[id] = byClass[id] or course
		table.insert(list, course)
	end
	return list, byClass
end

local function semesters(ctx: VitianCtx): Page?
	local list: { Fields } = {}
	for _, item in rows(ctx:call("getSemesterList").semesterList) do
		local id = scalar(item.semesterSubId)
		if id ~= "" then
			list[#list + 1] = { id = id, name = scalar(item.semesterDescription):gsub("%- AMR", "") }
		end
	end
	if #list == 0 then return nil end
	return { semesters = list, update_time = ctx.now_secs }
end

local function attendance(ctx: VitianCtx): Page?
	if not ctx.semester or ctx.semester == "" then return nil end
	local result: { Fields } = {}
	local response = ctx:call("attendanceView")
	local _, courses = registered(ctx)
	for _, row in rows(response.viewAttendanceCal) do
		if scalar(row.semesterSubId) ~= ctx.semester then continue end
		local class = scalar(row.classId)
		local course: Row = courses[class] or {}
		local _, room = location(scalar(course.roomNumber))
		local kind = scalar(row.courseType)
		local percent = shortNumber(row.attendancePercentage, "")
		result[#result + 1] = {
			serial = tostring(#result + 1), category = "",
			course_name = scalar(row.courseCode) .. " - " .. scalar(row.courseTitle) .. " - " .. fullType(kind),
			course_code = class .. " - " .. scalar(row.slotName) .. " - " .. dash(room),
			course_type = kind, faculty_detail = scalar(course.empName),
			classes_attended = shortNumber(row.totalStudentUnits, "0"), total_classes = shortNumber(row.totalUnits, "0"),
			attendance_percentage = if percent == "" then "" else percent .. "%",
			attendence_fat_cat = "-", debar_status = "-", course_id = scalar(row.courseId),
		}
	end
	if #result == 0 then return nil end
	return { records = result, semester_id = ctx.semester, update_time = ctx.now_secs }
end

local statuses: Fields = {
	p = "Present", present = "Present", a = "Absent", absent = "Absent", o = "On Duty", od = "On Duty", onduty = "On Duty",
}
local function fullAttendance(ctx: VitianCtx): Page?
	if not ctx.semester or ctx.semester == "" then return nil end
	local id, kind = ctx.args.course_id, ctx.args.course_type
	-- The calculator does not identify the semester in its answer. Resolve
	-- the class against attendanceView before asking for any detail rows.
	local meta: Row? = nil
	for _, row in rows(ctx:call("attendanceView").viewAttendanceCal) do
		if scalar(row.semesterSubId) == ctx.semester and scalar(row.courseId) == id and scalar(row.courseType) == kind then
			meta = row
			break
		end
	end
	if not meta then return nil end
	local response = ctx:call("acadAttendanceCalculator", {
		semesterSubId = ctx.semester, classId = scalar(meta.classId), attendanceSlot = scalar(meta.attendanceSlot),
		patternId = meta.patternId, courseId = id, courseType = kind, classGrpId = scalar(meta.classGroupId),
	})
	local result: { Fields } = {}
	for _, row in rows(response.attendanceDetail) do
		local day = scalar(row.attendanceDay):upper()
		if days[day] then day = day:sub(1, 3) end
		local range = scalar(row.classTime)
		local left, right = range:match("^([^%-]*)%-(.*)$")
		if left and right then
			local start, finish = minutes(left), minutes(right)
			if start and finish then range = clock(start) .. "-" .. clock(finish) end
		end
		local status = scalar(row.attendanceStatusDescription)
		if status == "" then status = scalar(row.attendanceStatus) end
		result[#result + 1] = {
			serial = tostring(#result + 1), date = scalar(row.attendanceDate), slot = scalar(row.attendanceSlot),
			day_time = day .. " / " .. range, status = statuses[status:lower():gsub(" ", "")] or status, remark = "",
		}
	end
	if #result == 0 then return nil end
	return { records = result, semester_id = ctx.semester, course_id = id, course_type = kind, update_time = ctx.now_secs }
end

local function timetable(ctx: VitianCtx): Page?
	if not ctx.semester or ctx.semester == "" then return nil end
	local grouped = ctx:call("allDayTimetable").timeTable
	if type(grouped) ~= "table" then return nil end
	local list, byClass = registered(ctx)
	local courses: { Fields } = json.decode("[]")
	local seen: { [string]: boolean } = {}
	for _, item in list do
		local code, kind = scalar(item.courseCode), fullType(scalar(item.courseType))
		local key = code .. "\0" .. kind
		if seen[key] then continue end
		seen[key] = true
		courses[#courses + 1] = { course_code = code, course_type = kind, name = scalar(item.courseTitle), credits = "" }
	end
	local slots: { Fields } = {}
	for _, weekday in groups(grouped) do
		local day = scalar(weekday):upper()
		for _, row in rows(grouped[weekday]) do
			if scalar(row.semesterSubId) ~= ctx.semester then continue end
			local course: Row = byClass[scalar(row.classId)] or {}
			local code = scalar(row.courseCode)
			if code == "" then code = scalar(course.courseCode) end
			local start, finish = minutes(scalar(row.classStartTime)), minutes(scalar(row.classEndTime))
			-- An unplaceable class must not look like a deletion.
			if not days[day] or not start or not finish or finish <= start or code == "" then return nil end
			local place = scalar(row.roomNumber)
			local block, room = location(if place == "" then scalar(course.roomNumber) else place)
			local kind = scalar(row.courseType)
			local upper = kind:upper()
			local lab = not upper:find("PROJECT") and (upper == "LO" or upper:match("LA$") or upper:find("LAB"))
			local name = scalar(row.slotName)
			local labels = name:split("+")
			local split = lab and #labels == math.floor((finish - start + 25) / 50)
			if not split then labels = { name } end
			local length = math.floor((finish - start) / #labels)
			for i, label in labels do
				slots[#slots + 1] = {
					serial = tostring(#slots + 1), day = day:sub(1, 3), slot = if split then scalar(label) else label,
					course_code = code, course_type = kind, block = block, room_no = room,
					start_time = clock(start + (i - 1) * length), end_time = clock(if i == #labels then finish else start + i * length),
					name = scalar(row.courseTitle), kind = if lab then "Lab" else "Theory", faculty = scalar(course.empName), credits = "",
				}
			end
		end
	end
	if #slots == 0 then return nil end
	table.sort(slots, function(a: Fields, b: Fields)
		if a.day ~= b.day then return days[a.day] < days[b.day] end
		if a.kind ~= b.kind then return a.kind == "Theory" end
		if a.start_time ~= b.start_time then return a.start_time < b.start_time end
		return assert(tonumber(a.serial)) < assert(tonumber(b.serial))
	end)
	for i, slot in slots do slot.serial = tostring(i) end
	return { slots = slots, courses = courses, semester_id = ctx.semester, update_time = ctx.now_secs }
end

local function natural(value: string): string
	return (value:lower():gsub("%d+", function(run: string)
		local digits = run:gsub("^0+", "")
		if #digits > 20 or (#digits == 20 and digits > "18446744073709551615") then digits = "18446744073709551615" end
		return "\0" .. string.rep("0", 20 - #digits) .. digits
	end))
end

local function assessments(items: { Row }): { Fields }
	local result: { Fields } = json.decode("[]")
	local keys: { [Fields]: { string } } = {}
	for i, item in items do
		local score, remark = scalar(item.marksGiven), scalar(item.remark)
		local n = tonumber(score)
		if remark == score or (n and n == tonumber(remark)) then remark = "" end
		local status = scalar(item.studentStatus)
		local mark: Fields = {
			markstitle = scalar(item.markTitle), maxmarks = shortNumber(item.maxMark, ""),
			weightage = shortNumber(item.weightagePercent, ""), weightagemark = shortNumber(item.weightageMarkView, ""),
			status = if status == "P" then "Present" elseif status == "A" then "Absent" else status,
			scoredmark = if n then tostring(n) .. (if n % 1 == 0 then ".0" else "") else score, remark = remark,
		}
		keys[mark] = { natural(mark.markstitle), natural(mark.maxmarks), natural(mark.weightage),
			mark.scoredmark, mark.status, mark.remark, string.format("%010d", i) }
		table.insert(result, mark)
	end
	table.sort(result, function(a: Fields, b: Fields)
		for i, value in keys[a] do
			if value ~= keys[b][i] then return value < keys[b][i] end
		end
		return false
	end)
	for i, mark in result do mark.serial = tostring(i) end
	return result
end

local function marks(ctx: VitianCtx): Page?
	if not ctx.semester or ctx.semester == "" then return nil end
	local response = ctx:call("activeSemMarkView")
	local result: { Row } = {}
	for _, name in groups(response) do
		for _, course in rows(response[name]) do
			if scalar(course.semesterSubId) ~= ctx.semester then continue end
			result[#result + 1] = {
				serial = tostring(#result + 1), coursecode = scalar(course.courseCode), coursetitle = scalar(course.courseTitle),
				coursetype = fullType(scalar(course.courseType)), faculity = "", slot = scalar(course.slotName),
				marks = assessments(rows(course.studentMarkList)),
			}
		end
	end
	if #result == 0 then return nil end
	local list = registered(ctx)
	for _, record in result do
		for _, course in list do
			if scalar(course.courseCode) == record.coursecode and fullType(scalar(course.courseType)) == record.coursetype then
				record.faculity = scalar(course.empName)
				break
			end
		end
	end
	return { records = result, semester_id = ctx.semester, update_time = ctx.now_secs }
end

local function exams(ctx: VitianCtx): Page?
	local semester = ctx.semester
	if not semester or semester == "" then return nil end
	local response = ctx:call("examScheduleView")
	local result: { Row } = {}
	for _, name in groups(response) do
		local records: { Fields } = {}
		for _, paper in rows(response[name]) do
			local id = scalar(paper.classId)
			if id:sub(1, #semester) ~= semester then continue end
			local parts = scalar(paper.seatNo):split("/")
			local seat, place, report = parts[1], parts[2] or "", table.concat(parts, "/", 3)
			if #parts == 1 and minutes(seat) then report, seat = seat, "" end
			records[#records + 1] = {
				serial = tostring(#records + 1), slot = scalar(paper.slot), course_name = scalar(paper.courseTitle),
				course_code = scalar(paper.courseCode), course_type = scalar(paper.courseType), course_id = id,
				exam_date = dash(paper.examDate), exam_session = dash(paper.examSession), exam_time = dash(paper.examTime),
				reporting_time = dash(report), venue = dash(paper.venue), seat_location = dash(place), seat_no = dash(seat),
			}
		end
		if #records > 0 then result[#result + 1] = { exam_type = scalar(name), records = records } end
	end
	if #result == 0 then return nil end
	return { exams = result, semester_id = semester, update_time = ctx.now_secs }
end

local function fields(row: Row, columns: { { string } }): { Fields }
	local result: { Fields } = {}
	for _, column in columns do
		local value = scalar(row[column[2]])
		if value ~= "" then result[#result + 1] = { label = column[1], value = value } end
	end
	return result
end

local function mentor(ctx: VitianCtx): Page?
	local detail = ctx:call("proctorDetail")
	local response = ctx:call("proctorMessage")
	if scalar(detail.employeeId) == "" or scalar(detail.firstName) == "" then return nil end
	local details = fields(detail, {
		{ "Faculty ID", "employeeId" }, { "Faculty Name", "firstName" }, { "Faculty Designation", "designation" },
		{ "School", "school" }, { "Cabin", "cabin" }, { "Faculty Email", "vitEmailId" }, { "Faculty Mobile Number", "mobileNumber" },
	})
	local messages: { Row } = json.decode("[]")
	for _, message in rows(response.proctorMessage) do
		if scalar(message.message) ~= "" then
			messages[#messages + 1] = { fields = fields(message, {
				{ "Message", "message" }, { "From", "firstName" }, { "Posted on", "postedDate" }, { "Expires on", "expiryDate" },
			}) }
		end
	end
	return { details = details, messages = messages, update_time = ctx.now_secs }
end

return {
	semesters = vitian_source({ page = "semesters", fetch = semesters }),
	attendance = vitian_source({ page = "attendance", fetch = attendance }),
	full_attendance = vitian_source({ page = "full_attendance", fetch = fullAttendance }),
	timetable = vitian_source({ page = "timetable", fetch = timetable }),
	marks = vitian_source({ page = "marks", fetch = marks }),
	exam_schedule = vitian_source({ page = "exam_schedule", fetch = exams }),
	mentor = vitian_source({ page = "mentor", fetch = mentor }),
}
