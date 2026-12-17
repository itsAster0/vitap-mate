--!strict

type Field = { label: string, value: string }
type Message = { fields: { Field } }
type Mentor = { details: { Field }, messages: { Message }, update_time: number }

local function parse(raw: { string }): Mentor
	local details: { Field } = json.decode("[]")
	for _, row in html.rows(raw[1]) do
		if #row.cells >= 2 then
			local label = html.word_text(row.cells[1])
			if label ~= "" then table.insert(details, { label = label, value = html.word_text(row.cells[2]) }) end
		end
	end
	local messages: { Message } = json.decode("[]")
	for _, container in html.tables(raw[2]) do
		local headings: { string }? = nil
		for _, row in html.rows_all(container.inner) do
			local values: { string } = {}
			for i, cell in row.cells do values[i] = html.word_text(cell) end
			if table.concat(values) == "" then continue end
			if not headings then
				headings = values
			else
				local fields: { Field } = {}
				for i, value in values do fields[i] = { label = headings[i] or "", value = value } end
				table.insert(messages, { fields = fields })
			end
		end
	end
	return { details = details, messages = messages, update_time = time.now_secs() }
end

return vtop_page({
	name = "mentor", title = "Mentor", version = 1, any_semester = true,
	fetch = function(ctx: VtopReadCtx): { string }
		local function menu(path: string): string
			return ctx:post(path, {
				{ "verifyMenu", true }, { "authorizedID", ctx.regno }, { "_csrf", ctx.csrf },
				{ "nocache", "@(new Date().getTime())" },
			}).body
		end
		return { menu("/vtop/proctor/viewProctorDetails"), menu("/vtop/proctor/viewMessagesSendByProctor") }
	end,
	parse = parse,
	is_empty = function(data: Mentor): boolean return #data.details == 0 and #data.messages == 0 end,
})
