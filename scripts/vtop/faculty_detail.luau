--!strict

type Field = { label: string, value: string }
type Hour = { day: string, timings: string }
type FacultyDetail = {
	emp_id: string, name: string, designation: string, department: string, school: string,
	email: string, cabin: string, intercom: string, mobile: string, research: string,
	photo: string, open_hours: { Hour }, extra: { Field }, update_time: number,
}

local function photo(raw: string): string
	for _, image in html.find_all(raw, "img") do
		local data = (image.attrs.src or ""):match("^data:.-base64,(.*)$")
		if data then return (data:gsub("%s", "")) end
	end
	return ""
end

local function contains(value: string, words: { string }): boolean
	for _, word in words do
		if value:find(word, 1, true) then return true end
	end
	return false
end

-- Match department and school before the more general "name".
local labels: { { string } } = {
	{ "cabin", "office", "room" }, { "designation" }, { "department" },
	{ "school", "centre", "center" }, { "intercom" }, { "mobile", "phone", "contact" },
	{ "research", "specialization", "specialisation" }, { "name" },
}

local function fieldName(label: string): string?
	local key = label:lower()
	if contains(key, { "e-mail", "email" }) and not key:find("personal") then return "email" end
	for _, words in labels do
		if contains(key, words) then return words[1] end
	end
	if key == "faculty id" or contains(key, { "employee id", "emp id" }) then return "emp_id" end
	return nil
end

local function employeeId(value: string): string
	return value:match("^%s*(.-)%s*$") or ""
end

local function parse(raw: string, args: { [string]: string }): FacultyDetail
	local fields: { [string]: string } = { emp_id = employeeId(args.emp_id) }
	local extra: { Field } = json.decode("[]")
	local hours: { Hour } = json.decode("[]")
	local seen: { [string]: boolean } = {}
	local function assign(label: string, value: string)
		local key = fieldName(label)
		if not key then
			table.insert(extra, { label = label, value = value })
		elseif not fields[key] or fields[key] == "" then
			fields[key] = value
		end
	end

	for _, container in html.tables(raw) do
		local body = html.word_text(container.inner):lower()
		local inHours = contains(body, { "open hours", "visiting hours", "weekday", "week day" })
			and not contains(body, { "e-mail", "email", "cabin", "designation" })
		for _, row in html.rows_all(container.inner) do
			local label = html.word_text(row.cells[1] or "")
			local key = label:lower()
			if #row.cells == 1 then
				if contains(key, { "open hours", "visiting hours" }) then
					inHours = true
				elseif contains(key, { "faculty", "profile" }) then
					inHours = false
				end
				continue
			end
			local value = html.word_text(row.cells[2] or "")
			if label == "" or value == "" then continue end
			if table.find({ "weekday", "week day", "day", "days" }, key)
				and contains(value:lower(), { "timing", "hour", "time", "slot" }) then
				inHours = true
			elseif inHours then
				local pair = label .. "\0" .. value
				if seen[pair] then continue end
				seen[pair] = true
				table.insert(hours, { day = label, timings = value })
			else
				assign(label, value)
			end
		end
	end
	if not fields.name and not fields.email and not fields.cabin and #extra == 0 then
		for _, row in html.rows(raw) do
			if #row.cells < 2 then continue end
			local label, value = html.word_text(row.cells[1]), html.word_text(row.cells[2])
			if label ~= "" and value ~= "" then assign(label, value) end
		end
	end
	return {
		emp_id = fields.emp_id, name = fields.name or "", designation = fields.designation or "",
		department = fields.department or "", school = fields.school or "", email = fields.email or "",
		cabin = fields.cabin or "", intercom = fields.intercom or "", mobile = fields.mobile or "",
		research = fields.research or "", photo = photo(raw), open_hours = hours, extra = extra,
		update_time = time.now_secs(),
	}
end

return vtop_page({
	name = "faculty_detail",
	title = "Faculty details",
	args = { "emp_id" },
	any_semester = true,
	version = 1,
	fetch = function(ctx: VtopReadCtx): string
		local id = employeeId(ctx.args.emp_id)
		assert(#id <= 40 and id:match("^[%w_]+$"), "Invalid faculty id")
		return ctx:post("/vtop/hrms/EmployeeSearch1ForStudent", {
			{ "_csrf", ctx.csrf }, { "authorizedID", ctx.regno }, { "x", time.http_date(ctx.now_secs) }, { "empId", id },
		}).body
	end,
	parse = parse,
	is_empty = function(data: FacultyDetail): boolean
		return data.name == "" and data.email == "" and data.cabin == "" and #data.open_hours == 0 and #data.extra == 0
	end,
})
