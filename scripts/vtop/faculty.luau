--!strict

type Entry = { name: string, emp_id: string, designation: string, school: string }
type Directory = { entries: { Entry }, update_time: number }

local function trim(s: string): string
	return (s:match("^%s*(.-)%s*$") or "")
end

local function contains(value: string, terms: { string }): boolean
	for _, term in terms do
		if value:find(term, 1, true) then return true end
	end
	return false
end

local function validId(id: string): boolean
	return #id <= 40 and id:match("^[%w_]+$") ~= nil
end

local function employee(cells: { string }): string?
	for i = #cells, 1, -1 do
		for _, tag in { "button", "a", "input" } do
			for _, action in html.find_all(cells[i], tag) do
				local attrs = action.attrs
				for _, key in { "id", "data-id", "data-empid", "value" } do
					local id = trim(attrs[key] or "")
					if validId(id) and id:find("%d") then return id end
				end
				local args = (attrs.onclick or ""):match("%((.-)%)") or ""
				for part in args:gmatch("[^,]+") do
					local id = trim(trim(part):gsub("^['\"]+", ""):gsub("['\"]+$", ""))
					if validId(id) and id:find("%d") then return id end
				end
			end
		end
	end
	return nil
end

local function scope(raw: string, depth: number): string?
	if depth < 64 then
		for _, div in html.find_all(raw, "div") do
			if div.attrs.id == "4a" then return div.inner end
			local inner = scope(div.inner, depth + 1)
			if inner then return inner end
		end
	end
	return nil
end

local headerNames = { "name of the faculty", "faculty name", "designation", "name of school", "view" }
local function entries(raw: string): { Entry }
	local result: { Entry } = json.decode("[]")
	local seen: { [string]: boolean } = {}
	for _, container in html.tables(scope(raw, 0) or raw) do
		local cols: { number }? = nil
		for _, row in html.rows_all(container.inner) do
			local name, designation, school = 0, 0, 0
			local header = false
			for i, cell in row.cells do
				local t = html.word_text(cell):lower()
				if table.find(headerNames, t) then header = true end
				if name == 0 and (t == "name" or contains(t, { "name of the faculty", "faculty name" })) then name = i end
				if designation == 0 and contains(t, { "designation", "title" }) then designation = i end
				if school == 0 and contains(t, { "school", "department", "centre", "center" }) then school = i end
			end
			if not cols and name > 0 then
				cols = { name, designation, school }
				continue
			end
			if header then continue end
			local id = employee(row.cells)
			if not id or seen[id] then continue end
			local indexes = cols or { 1, 2, 3 }
			local person = html.word_text(row.cells[indexes[1]] or "")
			if person == "" then continue end
			seen[id] = true
			table.insert(result, {
				emp_id = id, name = person, designation = html.word_text(row.cells[indexes[2]] or ""),
				school = html.word_text(row.cells[indexes[3]] or ""),
			})
		end
	end
	return result
end

return vtop_page({
	name = "faculty_directory", title = "Faculty", version = 1, any_semester = true,
	fetch = function(ctx: VtopReadCtx): { string }
		local menu = ctx:post("/vtop/hrms/employeeSearchForStudent", {
			{ "verifyMenu", true }, { "authorizedID", ctx.regno }, { "_csrf", ctx.csrf },
			{ "nocache", "@(new Date().getTime())" },
		}).body
		local directory = ctx:post("/vtop/hrms/EmployeeSearchForStudent", {
			{ "_csrf", ctx.csrf }, { "authorizedID", ctx.regno }, { "x", time.http_date(ctx.now_secs) }, { "empId", "" },
		}).body
		return { menu, directory }
	end,
	parse = function(raw: { string }): Directory
		local list = entries(raw[2])
		if #list == 0 then list = entries(raw[1]) end
		return { entries = list, update_time = time.now_secs() }
	end,
	is_empty = function(data: Directory): boolean return #data.entries == 0 end,
})
