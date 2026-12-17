--!strict

type SemesterData = { semesters: { { id: string, name: string } }, update_time: number }

local function trim(value: string): string
	return value:match("^%s*(.-)%s*$") or ""
end

local function parse(raw: string): SemesterData
	local data: SemesterData = { semesters = json.decode("[]"), update_time = time.now_secs() }
	for _, picker in html.find_all(raw, "select") do
		if picker.attrs.name ~= "semesterSubId" and picker.attrs.id ~= "semesterSubId" then continue end
		for _, option in html.find_all(picker.inner, "option") do
			local id = trim(option.attrs.value or "")
			local name = html.first_text(option.inner)
			if id ~= "" and name then
				-- Preserve the space before the removed campus suffix in stored names.
				table.insert(data.semesters, { id = id, name = trim(name):gsub("%- AMR", "") })
			end
		end
		break
	end
	return data
end

return vtop_page({
	name = "semesters",
	title = "Semesters",
	any_semester = true,
	version = 1,
	fetch = function(ctx: VtopReadCtx): string
		return ctx:post("/vtop/academics/common/StudentTimeTable", {
			{ "verifyMenu", "true" }, { "authorizedID", ctx.regno },
			{ "_csrf", ctx.csrf }, { "nocache", "@(new Date().getTime())" },
		}).body
	end,
	parse = parse,
	is_empty = function(data: SemesterData): boolean
		return #data.semesters == 0
	end,
})
