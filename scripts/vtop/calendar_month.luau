--!strict
-- A single processViewCalendar response. The grid carries days but no year or month per cell.

type CalendarEntry = { date: string, kind: string, group: string, note: string }

local function spansIn(src: string, spans: { string }): ()
	for _, span in html.find_all(src, "span") do
		local value = html.word_text(span.inner)
		if value ~= "" then table.insert(spans, value) end
		if span.inner:find("<", 1, true) then spansIn(span.inner, spans) end
	end
end

local function parse(raw: string, args: { [string]: string }): { CalendarEntry }
	local entries: { CalendarEntry } = json.decode("[]")
	local parts = (args.cal_date or ""):split("-")
	local month = if parts[2] and #parts[2] == 3 then time.parse_month(parts[2]) else nil
	local year = tonumber((parts[3] or ""):match("^%+?%d+$") or "")
	if not month or not year or year > 4294967295 then return entries end

	for _, cell in html.find_all(raw, "td") do
		local spans: { string } = {}
		spansIn(cell.inner, spans)
		local day = tonumber((spans[1] or ""):match("^%+?%d+$") or "")
		if not day or day < 1 or day > 31 then continue end
		local date = string.format("%04u-%02d-%02d", year, month, day)
		local previous: CalendarEntry? = nil
		for i = 2, #spans do
			local value = spans[i]
			if value:match("^%b()$") then
				if previous and previous.note == "" then
					previous.note = value:sub(2, -2):match("^%s*(.-)%s*$") or ""
				end
			else
				-- The last separator divides the group from names like "CAT - II".
				local kind, group = value:match("^(.*) %- (.*)$")
				local entry = { date = date, kind = kind or value, group = group or "", note = "" }
				table.insert(entries, entry)
				previous = entry
			end
		end
	end
	return entries
end

return vtop_page({
	name = "calendar_month",
	title = "Calendar month",
	args = { "cal_date" },
	version = 1,
	fetch = function(ctx: VtopReadCtx): string
		local semester = assert(ctx.semester, "Calendar requires a semester")
		return ctx:post("/vtop/processViewCalendar", {
			{ "_csrf", ctx.csrf }, { "calDate", ctx.args.cal_date }, { "semSubId", semester },
			{ "classGroupId", "COMB" }, { "authorizedID", ctx.regno },
		}).body
	end,
	parse = parse,
	is_empty = function(entries: { CalendarEntry }): boolean
		return #entries == 0
	end,
	-- Apply the same future-day and holiday rules as the semester calendar.
	diff = function(before: { CalendarEntry }, after: { CalendarEntry }): { ChangeDraft }
		local calendar = import("vtop/calendar")
		return calendar.diff({ entries = before }, { entries = after })
	end,
})
