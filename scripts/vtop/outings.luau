--!strict

type Fields = { [string]: string }
type Page = { records: { Fields }, student: any, notice: string, [string]: any }

local function trim(s: string): string
	return s:match("^%s*(.-)%s*$") or ""
end

local function clean(s: string): string
	local value = trim(s)
	return if value == "-" or value:lower() == "null" then "" else value
end

local function dmy(d: string, m: string, y: string): string?
	local day, month, year = tonumber(d), time.parse_month(m), tonumber(y)
	if day and month and year and year >= 1900 and year <= 2999
		and day >= 1 and day <= (time.days_in_month(year, month) or 0) then
		return time.iso_date(time.day_number(day, month, year))
	end
	return nil
end

local function normalize(raw: string): string
	local value = clean(raw)
	local iso = time.parse_iso(value)
	if iso then return time.iso_date(iso) end
	local d, m, y = value:match("^(%d+)[%s%-]+([^%s%-]+)[%s%-]+(%d+)$")
	if d and m and y then
		local date = dmy(d, m, y)
		if date then return date end
	end
	return value:match("^%S+") or ""
end

local function dateTime(cells: Fields, key: string): (string, string)
	local date, clock = cells[key .. " date"] or "", cells[key .. " time"] or ""
	if date ~= "" or clock ~= "" then return normalize(date), clean(clock) end
	local combined = cells[key] or ""
	local left, right = combined:match("^([^,]*),(.*)$")
	if left and right then return normalize(left), clean(right) end
	local d, m, y, t = combined:match("^(%d+) (%S+) (%d+) (.+)$")
	if d and m and y and t then
		local iso = dmy(d, m, y)
		if iso then return iso, clean(t) end
	end
	return normalize(combined), ""
end

local function actions(src: string): (string, string)
	local pass, cancel = "", ""
	for _, tag in { "a", "button" } do
		for _, el in html.find_all(src, tag) do
			local attrs = el.attrs
			local call = attrs.onclick or ""
			if call:find("deleteStudentBookingInfo", 1, true) then
				local id = trim(attrs["data-bookingid"] or call:match("deleteStudentBookingInfo%(%s*'([^']*)'") or "")
				if cancel == "" and id:match("^%w+$") then cancel = id end
			elseif tag == "a" and pass == "" then
				local url = attrs["data-url"] or attrs["data-leave-url"] or ""
				pass = (url:match("^[^?]*") or ""):match("[^/]*$") or ""
			end
		end
	end
	return pass, cancel
end

local function records(src: string, weekend: boolean): { Fields }
	local headers: { string } = {}
	for i, cell in html.find_all(src, "th") do
		local key = html.normalize_header(cell.inner)
		headers[i] = if key == "s.no" then "sl.no" else key
	end
	local result: { Fields } = json.decode("[]")
	for _, row in html.find_all(src, "tr") do
		local values = html.find_all(row.inner, "td")
		if #values == 0 or #values < #headers then continue end
		local cells: Fields = {}
		for i, key in headers do cells[key] = cells[key] or html.word_text(values[i].inner) end
		local pass, cancel = actions(row.inner)
		local record: Fields = {
			serial = cells["sl.no"] or "", place = cells["place of visit"] or "", purpose = cells["purpose of visit"] or "",
			status = cells.status or "", pass_id = pass, cancel_id = cancel,
		}
		if weekend then
			record.hostel_block = cells["hostel block"] or ""
			record.room_number = cells["room number"] or ""
			record.time_slot = cells.time or ""
			record.date = normalize(cells.date or "")
		else
			record.from_date, record.from_time = dateTime(cells, "from")
			record.to_date, record.to_time = dateTime(cells, "to")
		end
		table.insert(result, record)
	end
	return result
end

local function findById(src: string, tag: string, id: string, depth: number): string?
	if depth >= 64 then return nil end
	for _, item in html.find_all(src, tag) do
		if item.attrs.id == id then return item.inner end
		local nested = findById(item.inner, tag, id, depth + 1)
		if nested then return nested end
	end
	return nil
end

local function redNotice(src: string, depth: number): string?
	if depth >= 64 then return nil end
	for _, span in html.find_all(src, "span") do
		if (span.attrs.style or ""):lower():gsub(" ", ""):find("color:red", 1, true) then
			local value = html.word_text(span.inner)
			if value ~= "" then return value end
		end
		local nested = redNotice(span.inner, depth + 1)
		if nested then return nested end
	end
	return nil
end

local function locked(src: string, depth: number): string?
	if depth >= 64 then return nil end
	for _, div in html.find_all(src, "div") do
		for class in (div.attrs.class or ""):gmatch("%S+") do
			if class ~= "locked-banner" and class ~= "lv-locked" then continue end
			local parts: { string } = {}
			for _, tag in { "h2", "h3", "p" } do
				for _, el in html.find_all(div.inner, tag) do
					local value = html.word_text(el.inner)
					if value ~= "" then table.insert(parts, value) end
				end
			end
			return if #parts == 0 then html.word_text(div.inner) else table.concat(parts, " ")
		end
		local nested = locked(div.inner, depth + 1)
		if nested then return nested end
	end
	return nil
end

local function options(src: string, id: string): { Fields }
	local result: { Fields } = json.decode("[]")
	for _, option in html.find_all(findById(src, "select", id, 0) or "", "option") do
		local value = trim(option.attrs.value or "")
		if value ~= "" then result[#result + 1] = { value = value, label = value } end
	end
	return result
end

local function hours(src: string, id: string, last: number): { number }
	local result: { number } = {}
	for _, option in options(src, id) do
		local hour = tonumber(option.value)
		if hour and hour < 24 and option.value:match("^%+?%d+$") then table.insert(result, hour) end
	end
	if #result > 0 then return result end
	local a, b = src:match("fillHours%([\"']" .. id .. "[\"'],%s*['\"]?(%d+)['\"]?%s*,%s*['\"]?(%d+)")
	local lo, hi = tonumber(a), tonumber(b)
	local first = 6
	if lo and hi and lo <= hi and hi < 24 then first, last = lo, hi end
	for hour = first, last do table.insert(result, hour) end
	return result
end

local function weekdays(src: string): { number }
	local rule = src:match("beforeShowDay([^%]]*)") or ""
	local blocked: { [string]: boolean } = {}
	for d in rule:gmatch("!=%s*(%d)") do blocked[d] = true end
	if not next(blocked) then return { 0, 1 } end
	local result: { number } = json.decode("[]")
	for d = 0, 6 do
		if not blocked[tostring(d)] then table.insert(result, d) end
	end
	return result
end

local function unsigned(raw: string?, minimum: number): number?
	local value = tonumber(raw)
	if raw and raw:match("^%+?%d+$") and value and value >= minimum and value <= 4294967295 then return value end
	return nil
end

local function limit(src: string, id: string): number?
	local call = src:match("#" .. id .. "[\"']%)%.datepicker%((.-)}%)")
	return if call then unsigned(call:match("maxDate[%s:'\"+]*(%d+)"), 0) else nil
end

local function parse(raw: string, kind: string): Page
	local values: Fields = {}
	local lengths: { [string]: number } = {}
	for _, input in html.find_all(raw, "input") do
		local id = input.attrs.id
		if not id or values[id] then continue end
		values[id] = text.collapse_ws(input.attrs.value or "")
		lengths[id] = unsigned(trim(input.attrs.maxlength or ""), 1) or 20
	end
	local student = json.decode("null")
	if (values.regNo or "") ~= "" then
		student = {
			registration_number = values.regNo, name = values.name or "", application_no = values.applicationNo or "",
			gender = values.gender or "", hostel_block = values.hostelBlock or "", room_number = values.roomNo or "",
			parent_contact_number = values.parentContactNumber or "",
		}
	end
	local bookings = findById(raw, "table", "BookingRequests", 0) or ""
	local notice = values.jsonBom or ""
	if notice == "" or notice:lower() == "null" then
		-- A red status in a booking row is not a form-level notice.
		local a, b = raw:find(bookings, 1, true)
		local form = if a and b then raw:sub(1, a - 1) .. raw:sub(b + 1) else raw
		notice = redNotice(form, 0) or locked(raw, 0) or ""
	end
	local data: Page = {
		student = student, notice = notice, records = records(bookings, kind == "weekend"),
		purpose_max_length = lengths.purposeOfVisit or 20, update_time = time.now_secs(),
	}
	if kind == "weekend" then
		data.places = options(raw, "outPlace")
		data.time_slots = options(raw, "outTime")
		data.max_days_ahead = limit(raw, "outingDate") or 6
		data.weekdays = weekdays(raw)
	else
		data.out_hours = hours(raw, "outTimeHr", 22)
		data.in_hours = hours(raw, "inTimeHr", 20)
		data.place_max_length = lengths.placeOfVisit or 20
		data.max_days_ahead = limit(raw, "outDate") or (if kind == "vacation" then 0 else 30)
		data.max_days_away = if kind == "vacation" then unsigned(values.maxAllowed, 1) or 30
			else unsigned(raw:match("getDate%(%) %+[%s:'\"+]*(%d+)"), 0) or 15
	end
	return data
end

local function dayLabel(date: string): string
	local day = time.parse_iso(date)
	if not day then return trim(date) end
	local _, month, d = time.civil_date(day)
	local week = { "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun" }
	local months = { "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec" }
	return week[time.weekday(day)] .. " " .. tostring(d) .. " " .. months[month]
end

type Request = { id: string, key: string, status: string, normalized: string, about: string }
local function requests(data: Page): { Request }
	local list: { Request } = {}
	for _, row in data.records do
		local fields: { string } = if type(row.date) == "string" then { row.date, row.time_slot, row.place, row.purpose }
			else { row.from_date, row.from_time, row.to_date, row.to_time, row.place, row.purpose }
		for i, value in fields do fields[i] = text.collapse_ws(value):upper() end
		local pass = text.collapse_ws(row.pass_id)
		local status = text.collapse_ws(row.status)
		if status == "-" then status = "" end
		table.insert(list, {
			id = (if pass == "" then text.collapse_ws(row.cancel_id or "") else pass):upper(),
			key = table.concat(fields, "|"), status = status, normalized = status:upper():gsub(" ", ""),
			about = trim(row.place) .. ", " .. dayLabel(row.date or row.from_date),
		})
	end
	return list
end

local function changes(before: Page, after: Page, title: string): { ChangeDraft }
	local old = requests(before)
	local function take(row: Request, mode: string): Request?
		for i, prev in old do
			local id = row.id ~= "" and row.id == prev.id
			local key = row.key == prev.key
			if (mode == "same" and (id or key) and row.normalized == prev.normalized)
				or (mode == "id" and id) or (mode == "key" and key) then
				return table.remove(old, i)
			end
		end
		return nil
	end
	-- Remove unchanged requests first. Serial numbers move whenever a new row is prepended.
	local pending: { Request } = {}
	for _, row in requests(after) do
		if not take(row, "same") and row.status ~= "" then table.insert(pending, row) end
	end
	local drafts: { ChangeDraft } = json.decode("[]")
	for _, row in pending do
		local prev = take(row, "id") or take(row, "key")
		if not prev or prev.normalized == row.normalized then continue end
		local s = row.status:lower()
		local tone: "positive" | "danger" | "neutral" | "warning" = "neutral"
		if s:find("accepted") or s:find("approved") then tone = "positive"
		elseif not (s:find("waiting") or s:find("pending")) and (s:find("reject") or s:find("declin") or s:find("cancel")) then
			tone = "danger"
		end
		drafts[#drafts + 1] = {
			kind = "outing", title = title, body = row.status .. " · " .. row.about, urgent = tone == "danger",
			delta = { before = if prev.status ~= "" then prev.status else nil, after = row.status, tone = tone },
		}
	end
	return drafts
end

local function outing(kind: string, title: string, path: string): VtopPageSpec<Page>
	return vtop_page({
		name = kind .. "_outing", title = title, version = 1, any_semester = true,
		fetch = function(ctx: VtopReadCtx): string
			if kind == "weekend" then
				return ctx:post(path, {
					{ "verifyMenu", true }, { "authorizedID", ctx.regno }, { "_csrf", ctx.csrf },
					{ "nocache", "@(new Date().getTime())" },
				}).body
			end
			return ctx:post(path, {
				{ "authorizedID", ctx.regno }, { "_csrf", ctx.csrf }, { "x", time.http_date(ctx.now_secs) },
			}).body
		end,
		parse = function(raw: string): Page return parse(raw, kind) end,
		is_empty = function(data: Page): boolean
			return #data.records == 0 and type(data.student) ~= "table" and data.notice == ""
		end,
		diff = function(before: Page, after: Page): { ChangeDraft } return changes(before, after, title) end,
	})
end

return {
	general_outing = outing("general", "General outing", "/vtop/hostel/StudentGeneralOuting"),
	vacation_outing = outing("vacation", "Vacation request", "/vtop/hostel/StudentVacationRequest"),
	weekend_outing = outing("weekend", "Weekend outing", "/vtop/hostel/StudentWeekendOuting"),
}
