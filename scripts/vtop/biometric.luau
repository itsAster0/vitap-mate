--!strict

type Record = { serial: string, punch_date: string, punch_time: string, venue: string }
type Data = { records: { Record }, requested_date: string, update_time: number }

local function columns(cells: { string }): { number }?
	local headers = {}
	for i, cell in cells do headers[i] = html.normalize_header(cell) end
	local serial = html.find_header(headers, { "sl.no", "sl. no", "sl no", "s.no", "sno", "serial", "serial no", "#" },
		{ "sl.no", "sl. no", "sl no", "s.no", "serial" })
	local date = html.find_header(headers, { "punch date", "date" }, { "punch date", "date" })
	local clock = html.find_header(headers, { "punch time", "time" }, { "punch time", "time" })
	local venue = html.find_header(headers, { "venue", "location" }, { "venue", "location" })
	if serial and date and clock and venue and serial ~= date and serial ~= clock and serial ~= venue
		and date ~= clock and date ~= venue and clock ~= venue then
		return { serial, date, clock, venue }
	end
	return nil
end

local function parse(raw: string, args: { [string]: string }): Data
	local records: { Record } = json.decode("[]")
	local cols = { 1, 2, 3, 4 }
	for _, row in html.rows_all(raw) do
		local cells = row.cells
		if #cells < 4 then continue end
		local header = columns(cells)
		if header then
			cols = header
		elseif not row.is_th_only and #cells >= math.max(table.unpack(cols)) then
			local serial = html.word_text(cells[cols[1]])
			if serial:match("^%+?%d+$") and (tonumber(serial) or math.huge) <= 4294967295 then
				table.insert(records, {
					serial = serial, punch_date = html.word_text(cells[cols[2]]),
					punch_time = html.word_text(cells[cols[3]]), venue = html.word_text(cells[cols[4]]),
				})
			end
		end
	end
	return { records = records, requested_date = args.date, update_time = time.now_secs() }
end

return vtop_page({
	name = "biometric", title = "Biometric", version = 1, args = { "date" }, any_semester = true,
	fetch = function(ctx: VtopReadCtx): string
		local date = ctx.args.date
		local d, m, y = date:match("^(%d%d)/(%d%d)/(%d%d%d%d)$")
		local day = tonumber(d)
		assert(day and day > 0 and day <= (time.days_in_month(assert(tonumber(y)), assert(tonumber(m))) or 0), "Invalid biometric date")
		return ctx:post("/vtop/getStudBioHistory", {
			{ "_csrf", ctx.csrf }, { "fromDate", date }, { "authorizedID", ctx.regno },
		}).body
	end,
	parse = parse,
	is_empty = function(data: Data): boolean return #data.records == 0 end,
})
