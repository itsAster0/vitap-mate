--!strict
-- Save the preview first. A grid only gives day numbers, so replay needs its corresponding button.
type Entry = { date: string, kind: string, group: string, note: string }
type AcademicCalendarData = { entries: { Entry }, semester_id: string, update_time: number }
type Month = { date: string, year: number, month: number }

local function months(raw: string): { Month }
	local out: { Month } = {}
	local markup = raw:gsub("<!%-%-.-%-%->", "")
	-- VTOP can interleave links and buttons. Keep their document order.
	for at, tag in markup:gmatch("()<(%a+)%f[%A]") do
		local name = tostring(tag):lower()
		if name ~= "a" and name ~= "button" then continue end
		local el = html.find_first(markup:sub(tonumber(at) or 1), name)
		if not el then continue end
		local onclick = el.attrs.onclick or ""
		if not onclick:find("processViewCalendar(", 1, true) then continue end
		local args = html.js_call_args(onclick, "processViewCalendar")
		local date = if args then args[1] else nil
		if not date then continue end
		local parts = date:split("-")
		if #parts < 3 or #parts[2] ~= 3 then continue end
		local month, year = time.parse_month(parts[2]), tonumber(parts[3]:match("^%+?%d+$") or "")
		if month and year and year <= 4294967295 then
			table.insert(out, { date = date, month = month, year = year })
		end
	end
	return out
end

local function cached(args: { [string]: string }): { [string]: { Entry } }
	local saved: { [string]: { Entry } } = {}
	if args.previous and args.current_month then
		local entries: { Entry } = json.decode(args.previous)
		for _, e in entries do
			local month = e.date:sub(1, 7)
			if month < (args.current_month :: string) then
				saved[month] = saved[month] or {}
				table.insert(saved[month], e)
			end
		end
	end
	return saved
end

local function fetch(ctx: VtopReadCtx): { string }
	local semester = assert(ctx.semester, "Academic calendar requires a semester")
	local preview = ctx:post("/vtop/getDateForSemesterPreview", {
		{ "_csrf", ctx.csrf }, { "paramReturnId", "getDateForSemesterPreview" },
		{ "semSubId", semester }, { "authorizedID", ctx.regno },
	}).body
	local pages = { preview }
	local saved = cached(ctx.args)
	for _, m in months(preview) do
		if saved[string.format("%04d-%02d", m.year, m.month)] then
			table.insert(pages, "")
			continue
		end
		local grid = ctx:post("/vtop/processViewCalendar", {
			{ "_csrf", ctx.csrf }, { "calDate", m.date }, { "semSubId", semester },
			{ "classGroupId", "COMB" }, { "authorizedID", ctx.regno },
		})
		table.insert(pages, grid.body)
	end
	return pages
end

-- html.find_all skips nested matches. VTOP's calendar parser reads every descendant span.
local function spans(cell: string): { string }
	local labels: { string } = {}
	for _, outer in html.find_all(cell, "span") do
		table.insert(labels, html.word_text(outer.inner))
		for at in outer.inner:gmatch("()<[sS][pP][aA][nN]%f[%A]") do
			local inner = html.find_first(outer.inner:sub(tonumber(at) or 1), "span")
			if inner then table.insert(labels, html.word_text(inner.inner)) end
		end
	end
	return labels
end

local function read_month(raw: string, month: Month, entries: { Entry })
	for _, cell in html.find_all(raw, "td") do
		local date: string? = nil
		local previous: Entry? = nil
		for _, label in spans(cell.inner) do
			if label == "" then continue end
			if not date then
				local day = tonumber(label:match("^%+?%d+$") or "")
				if not day or day < 1 or day > 31 then break end
				date = string.format("%04d-%02d-%02d", month.year, month.month, day)
			elseif label:match("^%b()$") then
				if previous and previous.note == "" then previous.note = text.collapse_ws(label:sub(2, -2)) end
			else
				local kind, group = label:match("^(.*) %- (.*)$")
				local entry: Entry = { date = date, kind = kind or label, group = group or "", note = "" }
				table.insert(entries, entry)
				previous = entry
			end
		end
	end
end

local function parse(raw: string | { string }, args: { [string]: string }): AcademicCalendarData
	local pages = if type(raw) == "string" then { raw } else raw
	local entries: { Entry } = json.array()
	local saved = cached(args)
	for i, m in months(pages[1] or "") do
		local old = saved[string.format("%04d-%02d", m.year, m.month)]
		if old then
			for _, e in old do table.insert(entries, e) end
		elseif pages[i + 1] then
			read_month(pages[i + 1], m, entries)
		end
	end
	-- Same-day entries keep VTOP's order.
	local index: { [Entry]: number } = {}
	for i, e in entries do index[e] = i end
	table.sort(entries, function(a: Entry, b: Entry)
		return if a.date == b.date then index[a] < index[b] else a.date < b.date
	end)
	return { entries = entries, semester_id = args.semester or "", update_time = time.now_secs() }
end

local WEEK = { "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun" }
local MONTHS = { "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec" }

local function days(data: AcademicCalendarData, today: number): ({ [number]: string }, { number })
	local by_day: { [number]: { [string]: string } } = {}
	local order: { number } = {}
	for _, e in data.entries do
		local day = time.parse_iso(e.date)
		if not day or day < today then continue end
		local kind, note = text.collapse_ws(e.kind), text.collapse_ws(e.note)
		local label = if note == "" then kind else `{kind} ({note})`
		if not by_day[day] then
			by_day[day] = {}
			table.insert(order, day)
		end
		local key = label:lower()
		by_day[day][key] = by_day[day][key] or label
	end
	table.sort(order)
	local result: { [number]: string } = {}
	for day, unique in by_day do
		local labels: { string } = {}
		for _, label in unique do table.insert(labels, label) end
		table.sort(labels, function(a: string, b: string) return a:lower() < b:lower() end)
		result[day] = table.concat(labels, ", ")
	end
	return result, order
end

local function day_off(label: string?): boolean
	local lower = (label or ""):lower()
	return lower:find("holiday") ~= nil or lower:find("vacation") ~= nil or lower:find("no instructional") ~= nil
end

local function diff(before: AcademicCalendarData, after: AcademicCalendarData): { ChangeDraft }
	local out: { ChangeDraft } = json.array()
	local today = time.ist_today()
	local old, was = days(before, today)
	local new, now = days(after, today)
	if #now == 0 then return out end
	local lines: { string } = {}
	local delta: ChangeDelta? = nil
	local function changed(day: number, a: string?, b: string?)
		local _, month, d = time.civil_date(day)
		local when = `{WEEK[time.weekday(day)]} {d} {MONTHS[month]}`
		local detail = if not b then `{a} removed` elseif a then `{a} → {b}` else b
		table.insert(lines, `{when}: {detail}`)
		local off, free = day_off(a), day_off(b)
		delta = {
			before = a, after = b or "Removed", label = when,
			tone = if off == free then "neutral" elseif free then "positive" else "warning",
		}
	end
	for _, day in now do
		if not old[day] or old[day]:lower() ~= new[day]:lower() then changed(day, old[day], new[day]) end
	end
	for _, day in was do if not new[day] then changed(day, old[day], nil) end end
	local n = #lines
	if n == 0 then return out end
	local what = if n == 1 then "Day changed" else `{n} days changed`
	if n > 1 then delta = { after = `{n} days`, tone = "neutral" } end
	local change: ChangeDraft = {
		kind = "calendar", title = "Academic calendar", body = what .. " · " .. table.concat(lines, "; "),
		delta = delta :: ChangeDelta?,
	}
	table.insert(out, change)
	return out
end

return vtop_page({
	name = "academic_calendar", title = "Academic calendar", version = 1,
	fetch = fetch, parse = parse,
	is_empty = function(data: AcademicCalendarData): boolean return #data.entries == 0 end,
	diff = diff,
})
