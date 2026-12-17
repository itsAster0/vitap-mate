--!strict

type Field = { label: string, value: string }
type Group = { title: string, fields: { Field } }
type Section = { title: string, groups: { Group } }
type Profile = {
	name: string, registration_number: string, vit_email: string, program: string, school: string,
	photo: string, sections: { Section }, update_time: number,
}

local function hasClass(attrs: HtmlAttrs, name: string): boolean
	for class in (attrs.class or ""):gmatch("%S+") do
		if class == name then return true end
	end
	return false
end

local function notice(attrs: HtmlAttrs): boolean
	if (attrs.role or ""):lower() == "alert" then return true end
	for class in (attrs.class or ""):lower():gmatch("%S+") do
		if class == "alert" or class == "notice" or class == "banner" or class:match("^alert%-") then return true end
	end
	return false
end

local function groups(raw: string, fallback: { [string]: string }): { Group }
	local result: { Group } = {}
	local group: Group = { title = "", fields = {} }
	for _, row in html.rows(raw) do
		local label = html.word_text(row.cells[1] or "")
		if label == "" then continue end
		if #row.cells == 1 then
			group = { title = label, fields = {} }
		else
			if #group.fields == 0 then table.insert(result, group) end
			local value = html.word_text(row.cells[2])
			table.insert(group.fields, { label = label, value = value })
			fallback[label:lower()] = fallback[label:lower()] or value
		end
	end
	return result
end

local function parse(raw: string): Profile
	local header: { [string]: string } = {}
	local prev = ""
	for _, label in html.find_all(raw, "label") do
		local value = html.word_text(label.inner)
		local key = prev:lower():match("^(.-)%s*:$")
		if key and not value:match(":$") then header[key] = header[key] or value end
		prev = value
	end

	local sections: { Section } = json.decode("[]")
	local fallback: { [string]: string } = {}
	local excluded: { string } = {}
	-- The accordion is nested inside layout divs. The scanner returns only outer matches.
	local function visit(src: string, depth: number)
		if depth > 64 then return end
		for _, div in html.find_all(src, "div") do
			if hasClass(div.attrs, "accordion-item") then
				table.insert(excluded, div.inner)
				local list = groups(div.inner, fallback)
				if #list == 0 then continue end
				local title = ""
				for _, tag in { "h2", "h3", "h4", "div", "button" } do
					for _, item in html.find_all(div.inner, tag) do
						if hasClass(item.attrs, "accordion-header") then
							title = html.word_text(item.inner)
							break
						end
					end
					if title ~= "" then break end
				end
				table.insert(sections, { title = title, groups = list })
			else
				if notice(div.attrs) then table.insert(excluded, div.inner) end
				visit(div.inner, depth + 1)
			end
		end
	end
	visit(raw, 0)
	local name = ""
	for _, p in html.find_all(raw, "p") do
		local value = html.word_text(p.inner)
		if notice(p.attrs) or value == "" or #value > 100 or value:find("[:!?]") then continue end
		local words = value:lower():split(" ")
		if #words > 10 or table.find({ "note", "notice", "important" }, words[1]) then continue end
		local skip = false
		for _, src in excluded do
			if src:find(p.inner, 1, true) then
				skip = true
				break
			end
		end
		if not skip then
			name = value
			break
		end
	end
	local photo = ""
	for _, img in html.find_all(raw, "img") do
		local data = (img.attrs.src or ""):match("^data:.-base64,(.*)")
		if data then
			photo = data:gsub("%s", "")
			break
		end
	end
	local reg = header["register number"] or ""
	return {
		name = if name ~= "" then name else fallback["student name"] or "",
		registration_number = if reg ~= "" then reg else fallback["register number"] or "",
		vit_email = header["vit email"] or "", program = header["program & branch"] or "",
		school = header["school name"] or "", photo = photo, sections = sections, update_time = time.now_secs(),
	}
end

return vtop_page({
	name = "profile", title = "Profile", version = 1, any_semester = true,
	fetch = function(ctx: VtopReadCtx): string
		return ctx:post("/vtop/studentsRecord/StudentProfileAllView", {
			{ "verifyMenu", true }, { "authorizedID", ctx.regno }, { "_csrf", ctx.csrf },
			{ "nocache", "@(new Date().getTime())" },
		}).body
	end,
	parse = parse,
	is_empty = function(data: Profile): boolean
		return data.name == "" and #data.sections == 0
	end,
})
