--!strict
-- Outings: general, weekend and vacation requests, each with VTOP's rules for it, every request's
-- standing and pass, and a form to apply. A request is sent only after the student confirms it in the
-- app's own sheet, and shows as sent only once VTOP says so. Design: `features/outing`.

type Kind = "general" | "weekend" | "vacation"
type Option = { value: string, label: string }
type Student = { hostel_block: string?, room_number: string?, parent_contact_number: string? }
type GeneralRecord = {
	serial: string,
	place: string,
	purpose: string,
	from_date: string,
	from_time: string,
	to_date: string,
	to_time: string,
	status: string,
	pass_id: string,
	cancel_id: string,
}
type WeekendRecord = {
	serial: string,
	place: string,
	purpose: string,
	date: string,
	time_slot: string,
	status: string,
	pass_id: string,
	cancel_id: string,
}
type GeneralData = {
	student: Student?,
	notice: string,
	records: { GeneralRecord },
	out_hours: { number },
	in_hours: { number },
	place_max_length: number,
	purpose_max_length: number,
	max_days_ahead: number,
	max_days_away: number,
	update_time: number,
}
type WeekendData = {
	student: Student?,
	notice: string,
	records: { WeekendRecord },
	places: { Option },
	time_slots: { Option },
	purpose_max_length: number,
	max_days_ahead: number,
	--- 0 is Sunday.
	weekdays: { number },
	update_time: number,
}

--- What the form holds. Times are minutes since midnight, days are days since 1970.
type Form = {
	kind: Kind,
	place: string,
	purpose: string,
	leave_day: number,
	leave_minute: number,
	back_day: number,
	back_minute: number,
	--- Weekend: VTOP's values.
	spot: string?,
	slot: string?,
	day: number?,
	contact: string,
	--- Errors show once the student has tried to send.
	tried: boolean,
	--- Why VTOP didn't take the last try.
	failed: string?,
}
type State = {
	tab: Kind,
	form: Form?,
	--- The write waiting for VTOP, by effect id.
	sending: string?,
	--- Cancels and pass downloads under way, by effect id.
	busy: { string },
	--- Numbers each write, so an answer is never taken for another's.
	sent: number,
	--- Older requests shown, by tab.
	older: { Kind },
}

local KINDS: { { id: Kind, label: string, icon: Icon } } = {
	{ id = "general", label = "General", icon = "door-open" },
	{ id = "weekend", label = "Weekend", icon = "calendar-days" },
	{ id = "vacation", label = "Vacation", icon = "luggage" },
}
local TITLES: { [Kind]: string } = { general = "General outing", weekend = "Weekend outing", vacation = "Vacation" }

-- The engine refuses a tree over 1,500 nodes. A request card is at most 24, so a tab shows its newest
-- until the student asks for more, and the tabs beside it fewer.
local SHOWN_REQUESTS = 12
local MAX_REQUESTS = 30
local SIDE_REQUESTS = 8
local MAX_TEXT = 300
--- A vacation is applied for any day ahead: the picker still needs an end.
local OPEN_PICKER_DAYS = 365
local NOTICE_MINUTES = 24 * 60
local MONTHS = { "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec" }
local WEEKDAYS = { "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun" }
local NOT_CONFIRMED = "VTOP didn't confirm this. Check your requests list before trying again."
local DEMO = "The demo account can't send requests to VTOP."

local function trim(text: string): string
	return (string.match(text, "^%s*(.-)%s*$") or "")
end

--- Runs of spaces as one, as VTOP's form takes them.
local function tidy(text: string): string
	return (string.gsub(trim(text), "%s+", " "))
end

local function clip(text: string): string
	if #text <= MAX_TEXT then
		return text
	end
	local last = MAX_TEXT
	while last > 0 and bit32.band(string.byte(text, last + 1) or 0, 0xC0) == 0x80 do
		last -= 1
	end
	return string.sub(text, 1, last) .. "…"
end

-- Time ------------------------------------------------------------------------------------------

local function clock(minute: number): string
	local hour = minute // 60
	return string.format("%d:%02d %s", if hour % 12 == 0 then 12 else hour % 12, minute % 60, if hour < 12 then "AM" else "PM")
end

local function short_clock(minute: number): string
	return if minute % 60 == 0 then (string.gsub(clock(minute), ":00", "")) else clock(minute)
end

local function day_label(day: number): string
	local _, month, date = time.civil_date(day)
	return `{WEEKDAYS[time.weekday(day)]} {date} {MONTHS[month]}`
end

--- "11-Oct-2026", as VTOP's date fields post it.
local function vtop_day(day: number): string
	local year, month, date = time.civil_date(day)
	return string.format("%02d-%s-%04d", date, MONTHS[month], year)
end

--- "06:00 PM" to 1080.
local function minutes_of(text: string): number?
	local hour, minute, half = string.match(string.upper(text), "(%d+):?(%d*)%s*([AP]M)")
	local h = tonumber(hour)
	if not h or h > 12 then
		return nil
	end
	h = h % 12 + if half == "PM" then 12 else 0
	return h * 60 + (tonumber(minute) or 0)
end

--- "9:30 AM- 3:30PM" to both ends.
local function slot_times(slot: string): (number?, number?)
	local first, second = string.match(string.upper(slot), "^(.-[AP]M)(.*[AP]M)")
	if not first or not second then
		return nil, nil
	end
	return minutes_of(first), minutes_of(second)
end

local function slot_label(slot: string): string
	local from, to = slot_times(slot)
	return if from and to then `{clock(from)} – {clock(to)}` else trim(slot)
end

--- "1 d 3 h", "5 h 30 min".
local function trip_length(span: number): string
	if span <= 0 then
		return ""
	end
	local days, hours, minutes = span // 1440, span // 60 % 24, span % 60
	local parts: { string } = {}
	if days > 0 then
		table.insert(parts, `{days} d`)
	end
	if hours > 0 then
		table.insert(parts, `{hours} h`)
	end
	if days == 0 and minutes > 0 then
		table.insert(parts, `{minutes} min`)
	end
	return table.concat(parts, " ")
end

--- Whether the form offers `minute` for `hours`: its hour is listed, the last only at :00.
local function offered(hours: { number }, minute: number): boolean
	local last = hours[#hours]
	if not last then
		return true
	end
	local hour = minute // 60
	return table.find(hours, hour) ~= nil and (hour ~= last or minute % 60 == 0)
end

-- Requests --------------------------------------------------------------------------------------

type Standing = "approved" | "pending" | "rejected" | "other"
local STANDINGS: { [Standing]: { label: string?, tone: Tone, icon: Icon } } = {
	approved = { label = "APPROVED", tone = "success", icon = "check" },
	pending = { label = "PENDING", tone = "warning", icon = "hourglass" },
	rejected = { label = "REJECTED", tone = "danger", icon = "x" },
	other = { tone = "neutral", icon = "circle" },
}

local function standing(status: string): Standing
	local lower = string.lower(status)
	local function has(word: string): boolean
		return string.find(lower, word, 1, true) ~= nil
	end
	if has("accepted") or has("approved") then
		return "approved"
	elseif has("waiting") or has("pending") then
		return "pending"
	elseif has("reject") or has("declin") or has("cancel") then
		return "rejected"
	end
	return "other"
end

type Request = {
	key: string,
	place: string,
	purpose: string,
	status: string,
	standing: Standing,
	--- Minutes since 1970, for order.
	start: number,
	leave: string,
	back: string?,
	away: string?,
	highlight: string?,
	pass_id: string,
	cancel_id: string,
}

--- "OUT NOW", "TODAY", "TOMORROW" or "IN 3 DAYS" for a trip that is not over.
local function upcoming(start: number, finish: number, now: number, today: number): string?
	if finish < now then
		return nil
	elseif start <= now then
		return "OUT NOW"
	end
	local days = start // 1440 - today
	return if days == 0 then "TODAY" elseif days == 1 then "TOMORROW" else `IN {days} DAYS`
end

local function general_request(record: GeneralRecord, now: number, today: number): Request
	local from_day, to_day = time.parse_iso(record.from_date), time.parse_iso(record.to_date)
	local from_minute, to_minute = minutes_of(record.from_time), minutes_of(record.to_time)
	local start = if from_day then from_day * 1440 + (from_minute or 0) else 0
	local finish = if to_day then to_day * 1440 + (to_minute or 1439) else start
	local standing = standing(record.status)
	local away: string? = nil
	if from_day and to_day then
		local days = to_day - from_day
		away = if days > 0 then `{days + 1} days`
			elseif from_minute and to_minute then trip_length(to_minute - from_minute)
			else nil
	end
	return {
		key = `{record.from_date}|{record.from_time}|{record.place}|{record.purpose}`,
		place = clip(trim(record.place)),
		purpose = clip(trim(record.purpose)),
		status = clip(trim(record.status)),
		standing = standing,
		start = start,
		leave = if from_day
			then (if from_minute then `{day_label(from_day)}, {clock(from_minute)}` else day_label(from_day))
			else trim(record.from_date),
		back = if to_day then (if to_minute then `{day_label(to_day)}, {clock(to_minute)}` else day_label(to_day)) else nil,
		away = if away ~= "" then away else nil,
		highlight = if from_day and to_day and standing ~= "rejected" then upcoming(start, finish, now, today) else nil,
		pass_id = trim(record.pass_id),
		cancel_id = trim(record.cancel_id),
	}
end

local function weekend_request(record: WeekendRecord, now: number, today: number): Request
	local day = time.parse_iso(record.date)
	local from, to = slot_times(record.time_slot)
	local start = if day then day * 1440 + (from or 0) else 0
	local standing = standing(record.status)
	return {
		key = `weekend|{record.date}|{record.time_slot}|{record.place}|{record.purpose}`,
		place = clip(trim(record.place)),
		purpose = clip(trim(record.purpose)),
		status = clip(trim(record.status)),
		standing = standing,
		start = start,
		leave = if day then day_label(day) else trim(record.date),
		back = slot_label(record.time_slot),
		away = if from and to and to > from then trip_length(to - from) else nil,
		highlight = if day and from and to and standing ~= "rejected"
			then upcoming(day * 1440 + from, day * 1440 + to, now, today)
			else nil,
		pass_id = trim(record.pass_id),
		cancel_id = trim(record.cancel_id),
	}
end

--- Newest first, with keys made unique.
local function requests_of(kind: Kind, data: any, now: number, today: number): { Request }
	local out: { Request } = {}
	for _, record in data.records do
		table.insert(out, if kind == "weekend" then weekend_request(record, now, today) else general_request(record, now, today))
	end
	table.sort(out, function(a: Request, b: Request): boolean
		return a.start > b.start
	end)
	local seen: { [string]: number } = {}
	for _, request in out do
		local nth = (seen[request.key] or 0) + 1
		seen[request.key] = nth
		if nth > 1 then
			request.key ..= `.{nth}`
		end
	end
	return out
end

local function pass_path(kind: Kind, pass_id: string): string
	return if kind == "weekend"
		then `/vtop/hostel/downloadOutingForm/{text.url_encode(pass_id)}`
		else `/vtop/hostel/downloadLeavePass/{text.url_encode(pass_id)}`
end

local function request_card(kind: Kind, request: Request, state: State, ctx: ScreenCtx): UiNode
	local look = STANDINGS[request.standing]
	local pass_id = `pass:{kind}:{request.pass_id}`
	local cancel_id = `cancel:{kind}:{request.cancel_id}`
	local cancelling = table.find(state.busy, cancel_id) ~= nil
	local passing = table.find(state.busy, pass_id) ~= nil
	local times: Children = {
		ui.column({ key = "leave", gap = "none", grow = true }, {
			ui.text({ text = if kind == "weekend" then "DAY" else "LEAVE", style = "label_small", tone = "neutral" }),
			ui.text({ text = request.leave, style = "label_large" }),
		}),
		ctx.insights and request.away ~= nil and ui.badge({
			key = "away",
			label = `{request.away} away`,
			tone = if request.standing == "approved" then "success" else "neutral",
		}),
		if request.back
			then ui.column({ key = "back", gap = "none", grow = true, align = "end" }, {
				ui.text({ text = if kind == "weekend" then "SLOT" else "BACK", style = "label_small", tone = "neutral" }),
				ui.text({ text = request.back, style = "label_large", align = "end" }),
			})
			else false,
	}
	return ui.section_card({ key = request.key }, {
		ui.column({ gap = "md" }, {
			ui.row({ gap = "md", align = "center" }, {
				ui.icon({ icon = look.icon, tone = look.tone, circle = true }),
				ui.column({ gap = "none", grow = true }, {
					ui.text({ text = request.place, style = "title_medium", max_lines = 2 }),
					request.purpose ~= "" and ui.text({ text = request.purpose, style = "body_medium", tone = "neutral", max_lines = 1 }),
				}),
			}),
			ui.row({ gap = "sm", align = "center" }, times),
			ui.row({ gap = "xs", align = "center", wrap = true }, {
				ui.badge({ label = look.label or request.status, tone = look.tone, chip = true }),
				if request.highlight then ui.badge({ label = request.highlight, tone = "accent", chip = true }) else false,
				request.standing == "pending" and request.status ~= "" and ui.text({
					text = request.status,
					style = "label_medium",
					tone = "warning",
				}),
				request.standing == "approved" and request.pass_id ~= "" and ui.button({
					label = "Pass",
					icon = "download",
					style = "outline",
					small = true,
					phase = if passing then "busy" else "idle",
					on_press = { name = "pass", arg = request.pass_id },
				}),
				request.cancel_id ~= "" and ui.button({
					label = "Cancel",
					icon = "trash-2",
					style = "danger",
					small = true,
					phase = if cancelling then "busy" else "idle",
					busy_label = "Cancelling…",
					disabled = ctx.demo,
					on_press = { name = "cancel", arg = request.key },
				}),
			}),
		}),
	})
end

-- Rules -------------------------------------------------------------------------------------------

local function weekend_dates(data: WeekendData, today: number): { number }
	-- Sundays and Mondays when they are tomorrow, as VTOP allows.
	local days = table.clone(data.weekdays)
	local tomorrow = time.weekday(today + 1) % 7
	if (tomorrow == 0 or tomorrow == 1) and not table.find(days, tomorrow) then
		table.insert(days, tomorrow)
	end
	local dates: { number } = {}
	for i = 1, data.max_days_ahead do
		if table.find(days, time.weekday(today + i) % 7) then
			table.insert(dates, today + i)
		end
	end
	return dates
end

local function weekday_names(days: { number }): string
	local sorted = table.clone(days)
	table.sort(sorted)
	local names: { string } = {}
	for _, day in sorted do
		table.insert(names, WEEKDAYS[if day == 0 then 7 else day])
	end
	return table.concat(names, " & ")
end

local function rules_card(kind: Kind, data: any, ctx: ScreenCtx): UiNode
	local tiles: Children = {}
	local open: boolean = data.student ~= nil
	if kind == "weekend" then
		local dates = weekend_dates(data, ctx.today)
		open = open and #dates > 0
		table.insert(tiles, ui.stat_tile({ key = "days", value = weekday_names(data.weekdays), label = "Outing days", icon = "calendar-days" }))
		table.insert(tiles, ui.stat_tile({ key = "next", value = if dates[1] then day_label(dates[1]) else "—", label = "Next", icon = "calendar" }))
		table.insert(tiles, ui.stat_tile({ key = "slots", value = tostring(#data.time_slots), label = "Time slots", icon = "clock" }))
		table.insert(tiles, ui.stat_tile({ key = "places", value = tostring(#data.places), label = "Places", icon = "map-pin" }))
	else
		local out, back = data.out_hours, data.in_hours
		table.insert(tiles, ui.stat_tile({
			key = "apply",
			value = if kind == "vacation" then "Any day" else `24 h – {data.max_days_ahead} d`,
			label = if kind == "vacation" then "From today, no notice" else "Apply ahead",
			icon = "calendar-range",
		}))
		if data.max_days_away > 0 then
			table.insert(tiles, ui.stat_tile({ key = "stay", value = `{data.max_days_away} days`, label = "Stay up to", icon = "luggage" }))
		end
		if #out > 0 then
			table.insert(tiles, ui.stat_tile({
				key = "leave",
				value = `{short_clock(out[1] * 60)} – {short_clock(out[#out] * 60)}`,
				label = "Leave",
				icon = "log-out",
			}))
		end
		if #back > 0 then
			table.insert(tiles, ui.stat_tile({ key = "back", value = short_clock(back[#back] * 60), label = "Back by", icon = "log-in" }))
		end
	end
	local student = data.student
	local hostel = if student and student.hostel_block and student.room_number
		then `{trim(student.hostel_block)} · Room {trim(student.room_number)}`
		else nil
	local notice = trim(data.notice or "")
	if kind == "weekend" and open == false and data.student ~= nil and notice == "" then
		notice = "No weekend outing days are open this week."
	end
	return ui.hero({ key = "rules", title = TITLES[kind], subtitle = hostel, mood = if open then "live" else "calm" }, {
		ui.row({ gap = "sm", wrap = true }, tiles),
		notice ~= "" and ui.callout({ icon = "info", text = clip(notice), tone = "warning" }),
		ui.button({
			label = if open then "New request" else "Applications closed",
			icon = if open then "plus" else "ban",
			style = "primary",
			disabled = not open,
			on_press = { name = "new", arg = kind },
		}),
	})
end

-- The form --------------------------------------------------------------------------------------

type Problems = {
	place: string?,
	purpose: string?,
	leaving: string?,
	returning: string?,
	day: string?,
	contact: string?,
	away: string?,
}

local function text_error(value: string, max: number, missing: string): string?
	local text = tidy(value)
	if text == "" then
		return missing
	elseif utf8.len(text) and (utf8.len(text) :: number) > max then
		return `At most {max} characters`
	end
	return nil
end

local function general_problems(form: Form, data: GeneralData, ctx: ScreenCtx): Problems
	local day, minute = time.ist_day_and_minute(ctx.now_ms)
	local now = day * 1440 + minute
	local leaving = form.leave_day * 1440 + form.leave_minute
	local returning = form.back_day * 1440 + form.back_minute
	local notice = if form.kind == "vacation" then 0 else NOTICE_MINUTES
	local problems: Problems = {
		place = text_error(form.place, data.place_max_length, "Add where you're going"),
		purpose = text_error(form.purpose, data.purpose_max_length, "Add why you're going"),
	}
	local out, back = data.out_hours, data.in_hours
	local last_day = if form.kind == "vacation" then nil else day + data.max_days_ahead
	if last_day and form.leave_day > last_day then
		problems.leaving = `You can apply up to {data.max_days_ahead} days ahead (by {day_label(last_day)}).`
	elseif not offered(out, form.leave_minute) and #out > 0 then
		problems.leaving = `Leave between {clock(out[1] * 60)} and {clock(out[#out] * 60)}`
	elseif leaving - now < notice then
		local earliest = now + notice
		problems.leaving = `Needs 24 h notice: leave after {day_label(earliest // 1440)}, {clock(earliest % 1440)}`
	elseif leaving < now then
		problems.leaving = "That time has passed"
	end
	local away = data.max_days_away
	local last_back = if away > 0 then form.leave_day + away - (if form.kind == "vacation" then 1 else 0) else nil
	if not offered(back, form.back_minute) and #back > 0 then
		problems.returning = `Be back between {clock(back[1] * 60)} and {clock(back[#back] * 60)}`
	elseif returning <= leaving then
		problems.returning = "Return time must be after your leaving time."
	elseif last_back and form.back_day > last_back then
		problems.returning = `You can stay up to {away} days (back by {day_label(last_back)}).`
	end
	if not problems.leaving and not problems.returning then
		local length = trip_length(returning - leaving)
		problems.away = if length ~= "" then `Away for {length}` else nil
	end
	return problems
end

local function weekend_problems(form: Form, data: WeekendData, ctx: ScreenCtx): Problems
	local problems: Problems = {
		purpose = text_error(form.purpose, data.purpose_max_length, "Add why you're going"),
	}
	if not form.day then
		problems.day = "Pick a day"
	elseif not table.find(weekend_dates(data, ctx.today), form.day) then
		problems.day = "VTOP doesn't allow weekend outings on this day."
	end
	if not form.spot then
		problems.place = "Pick a place"
	end
	if not form.slot then
		problems.returning = "Pick a time slot"
	end
	if not string.match(trim(form.contact), "^%d%d%d%d%d%d%d%d%d%d$") then
		problems.contact = "Enter a 10-digit mobile number."
	end
	return problems
end

local function has_problem(problems: Problems): boolean
	return (problems.place or problems.purpose or problems.leaving or problems.returning or problems.day or problems.contact)
		~= nil
end

--- Just over the notice from now with ten minutes to fill the form in, on the next half hour, within
--- the hours offered; back at the latest return that day, else the next.
local function new_form(kind: Kind, data: any, ctx: ScreenCtx): Form
	local today, minute = time.ist_day_and_minute(ctx.now_ms)
	local form: Form = {
		kind = kind,
		place = "",
		purpose = "",
		leave_day = today,
		leave_minute = 0,
		back_day = today,
		back_minute = 0,
		contact = "",
		tried = false,
	}
	if kind == "weekend" then
		form.contact = trim((data.student and data.student.parent_contact_number) or "")
		form.day = weekend_dates(data, today)[1]
		return form
	end
	local out: { number }, back: { number } = data.out_hours, data.in_hours
	local at = today * 1440 + minute + (if kind == "vacation" then 0 else NOTICE_MINUTES) + 10
	at = (at + 29) // 30 * 30
	local day, clock_minute = at // 1440, at % 1440
	if #out > 0 and clock_minute < out[1] * 60 then
		clock_minute = out[1] * 60
	elseif #out > 0 and clock_minute > out[#out] * 60 then
		day, clock_minute = day + 1, out[1] * 60
	end
	form.leave_day, form.leave_minute = day, clock_minute
	local latest = if #back > 0 then back[#back] * 60 else 20 * 60
	form.back_day = if latest > clock_minute then day else day + 1
	form.back_minute = latest
	return form
end

local function time_slider(key: string, label: string, minute: number, hours: { number }, action: string): UiNode
	local first = if #hours > 0 then hours[1] * 60 else 0
	local last = if #hours > 0 then hours[#hours] * 60 else 23 * 60 + 30
	return ui.column({ key = key, gap = "xs" }, {
		ui.row({ gap = "sm", align = "center" }, {
			ui.text({ text = label, style = "label_large", tone = "neutral", grow = true }),
			ui.text({ text = clock(minute), style = "title_medium", emphasized = true, roll = true }),
		}),
		ui.slider({
			label = label,
			value = math.clamp(minute, first, last),
			min = first,
			max = math.max(last, first + 30),
			step = 30,
			on_change = action,
		}),
	})
end

local function general_fields(form: Form, data: GeneralData, ctx: ScreenCtx, problems: Problems): Children
	local shown = if form.tried then problems else {} :: Problems
	local today = ctx.today
	local last_leave = if form.kind == "vacation" then today + OPEN_PICKER_DAYS else today + data.max_days_ahead
	local away = data.max_days_away
	local last_back = if away > 0
		then form.leave_day + away - (if form.kind == "vacation" then 1 else 0)
		else form.leave_day + OPEN_PICKER_DAYS
	return {
		ui.text_field({
			key = "place",
			label = "Place",
			value = form.place,
			placeholder = "Where you're going",
			max_chars = data.place_max_length,
			error = shown.place,
			on_change = "place",
		}),
		ui.text_field({
			key = "purpose",
			label = "Purpose",
			value = form.purpose,
			placeholder = "Why you're going",
			max_chars = data.purpose_max_length,
			error = shown.purpose,
			on_change = "purpose",
		}),
		ui.day_picker({
			key = "leave_day",
			label = "Leaving on",
			day = form.leave_day,
			first = today,
			last = math.max(last_leave, today),
			error = shown.leaving,
			on_pick = "leave_day",
		}),
		time_slider("leave_time", "Leaving at", form.leave_minute, data.out_hours, "leave_minute"),
		ui.day_picker({
			key = "back_day",
			label = "Back on",
			day = form.back_day,
			first = form.leave_day,
			last = math.max(last_back, form.leave_day),
			error = shown.returning,
			on_pick = "back_day",
		}),
		time_slider("back_time", "Back by", form.back_minute, data.in_hours, "back_minute"),
		ctx.insights and problems.away ~= nil and ui.badge({ key = "away", label = problems.away :: string, icon = "clock", tone = "accent" }),
	}
end

local function weekend_fields(form: Form, data: WeekendData, ctx: ScreenCtx, problems: Problems): Children
	local shown = if form.tried then problems else {} :: Problems
	local function chips(key: string, title: string, error: string?, options: { Option }, picked: string?, action: string): UiNode
		local row: Children = {}
		for i, option in options do
			table.insert(row, ui.choice_chip({
				key = `{i}.{option.value}`,
				label = clip(trim(option.label)),
				selected = option.value == picked,
				on_press = { name = action, arg = option.value },
			}))
		end
		return ui.column({ key = key, gap = "xs" }, {
			ui.text({ text = title, style = "label_large", tone = "neutral" }),
			ui.row({ gap = "sm", wrap = true }, row),
			if error then ui.text({ text = error, style = "label_medium", tone = "danger" }) else false,
		})
	end
	local days: { Option } = {}
	for _, day in weekend_dates(data, ctx.today) do
		table.insert(days, { value = tostring(day), label = day_label(day) })
	end
	local slots: { Option } = {}
	for _, slot in data.time_slots do
		table.insert(slots, { value = slot.value, label = slot_label(slot.label) })
	end
	return {
		chips("day", "Day", shown.day, days, if form.day then tostring(form.day) else nil, "weekend_day"),
		chips("spot", "Place", shown.place, data.places, form.spot, "spot"),
		chips("slot", "Time slot", shown.returning, slots, form.slot, "slot"),
		ui.text_field({
			key = "purpose",
			label = "Purpose",
			value = form.purpose,
			placeholder = "Why you're going",
			max_chars = data.purpose_max_length,
			error = shown.purpose,
			on_change = "purpose",
		}),
		ui.text_field({
			key = "contact",
			label = "Contact number",
			value = form.contact,
			input = "phone",
			max_chars = 10,
			error = shown.contact,
			on_change = "contact",
		}),
	}
end

local function data_for(ctx: ScreenCtx, kind: Kind): any?
	local page = ctx.pages[kind .. "_outing"]
	return if page and page.status == "ready" then page.data else nil
end

local function problems_for(form: Form, data: any, ctx: ScreenCtx): Problems
	return if form.kind == "weekend" then weekend_problems(form, data, ctx) else general_problems(form, data, ctx)
end

local function form_sheet(form: Form, state: State, ctx: ScreenCtx): UiNode | false
	local data = data_for(ctx, form.kind)
	if not data then
		return false
	end
	local problems = problems_for(form, data, ctx)
	local fields = if form.kind == "weekend" then weekend_fields(form, data, ctx, problems) else general_fields(form, data, ctx, problems)
	local sending = state.sending ~= nil
	local blocks: Children = {}
	if ctx.demo then
		table.insert(blocks, ui.callout({ key = "demo", icon = "info", text = DEMO, tone = "neutral" }))
	end
	for _, field in fields do
		table.insert(blocks, field)
	end
	if form.failed then
		table.insert(blocks, ui.callout({ key = "failed", icon = "triangle-alert", text = clip(form.failed), tone = "danger" }))
	elseif form.tried and has_problem(problems) then
		table.insert(blocks, ui.callout({ key = "check", icon = "triangle-alert", text = "Check the fields marked in red.", tone = "danger" }))
	end
	table.insert(blocks, ui.button({
		key = "send",
		label = "Send request",
		icon = "check",
		style = "primary",
		disabled = ctx.demo,
		phase = if sending then "busy" else "idle",
		busy_label = "Waiting for VTOP…",
		on_press = "send",
	}))
	return ui.sheet({ key = "form", title = `New {string.lower(TITLES[form.kind])}`, on_dismiss = "close" }, blocks)
end

-- Writes ----------------------------------------------------------------------------------------

local function kv(key: string, value: string): Kv
	return { key = key, value = value }
end

local function apply_effect(id: string, form: Form, data: any): Effect
	local summary: { Kv }, fields: { Kv }
	if form.kind == "weekend" then
		local day = form.day :: number
		local place, slot = form.spot :: string, form.slot :: string
		local slot_shown = slot
		for _, option in (data :: WeekendData).time_slots do
			slot_shown = if option.value == slot then slot_label(option.label) else slot_shown
		end
		summary = { kv("Place", place), kv("Day", day_label(day)), kv("Time", slot_shown), kv("Purpose", tidy(form.purpose)) }
		fields = {
			kv("outPlace", place),
			kv("purposeOfVisit", tidy(form.purpose)),
			kv("outingDate", vtop_day(day)),
			kv("outTime", slot),
			kv("contactNumber", trim(form.contact)),
		}
	else
		summary = {
			kv("Place", tidy(form.place)),
			kv("Purpose", tidy(form.purpose)),
			kv("Leave", `{day_label(form.leave_day)}, {clock(form.leave_minute)}`),
			kv("Back", `{day_label(form.back_day)}, {clock(form.back_minute)}`),
		}
		fields = {
			kv("placeOfVisit", tidy(form.place)),
			kv("purposeOfVisit", tidy(form.purpose)),
			kv("outDate", vtop_day(form.leave_day)),
			kv("outTimeHr", string.format("%02d", form.leave_minute // 60)),
			kv("outTimeMin", string.format("%02d", form.leave_minute % 60)),
			kv("inDate", vtop_day(form.back_day)),
			kv("inTimeHr", string.format("%02d", form.back_minute // 60)),
			kv("inTimeMin", string.format("%02d", form.back_minute % 60)),
		}
	end
	return {
		type = "propose_write",
		id = id,
		write = `apply_{form.kind}_outing`,
		title = `Send this {string.lower(TITLES[form.kind])} request?`,
		summary = summary,
		fields = fields,
	}
end

local function cancel_effect(id: string, kind: Kind, request: Request): Effect
	return {
		type = "propose_write",
		id = id,
		write = "cancel_outing",
		title = "Cancel this request?",
		summary = { kv("Place", request.place), kv("Leave", request.leave), kv("Status", request.status) },
		fields = { kv("kind", kind), kv("cancel_id", request.cancel_id) },
	}
end

local function refresh(kind: Kind): Effect
	return { type = "refresh_page", page = kind .. "_outing" }
end

local function toast(title: string, message: string?, tone: Tone): Effect
	return { type = "toast", title = title, message = message, tone = tone }
end

local function haptic(style: HapticStyle): Effect
	return { type = "haptic", style = style }
end

-- The screen ------------------------------------------------------------------------------------

local function tab_list(kind: Kind, state: State, ctx: ScreenCtx, cards: number): UiNode
	local page = ctx.pages[kind .. "_outing"]
	local rows: Children = {}
	if not page or page.status == "loading" then
		table.insert(rows, ui.empty_state({ key = "loading", icon = "hourglass", title = `Loading {string.lower(TITLES[kind])} requests…` }))
	elseif page.status == "failed" then
		table.insert(rows, ui.empty_state({
			key = "failed",
			icon = "cloud-off",
			title = "Couldn't load your requests",
			message = clip(page.message),
			below = ui.button({ label = "Try again", icon = "refresh-cw", style = "tonal", on_press = { name = "retry", arg = kind } }),
		}))
	else
		local data = page.data
		local day, minute = time.ist_day_and_minute(ctx.now_ms)
		table.insert(rows, rules_card(kind, data, ctx))
		local requests = requests_of(kind, data, day * 1440 + minute, day)
		if #requests == 0 then
			table.insert(rows, ui.empty_state({ key = "none", icon = "inbox", title = "No requests yet" }))
		else
			table.insert(rows, ui.section_header({ key = "requests", title = `Requests · {#requests}` }))
		end
		for i, request in requests do
			if i > cards then
				table.insert(rows, ui.button({
					key = "older",
					label = `Show {#requests - cards} older`,
					style = "ghost",
					on_press = { name = "older", arg = kind },
				}))
				break
			end
			table.insert(rows, request_card(kind, request, state, ctx))
		end
		table.insert(rows, ui.updated_line({ key = "updated", updated_at = data.update_time }))
	end
	return ui.lazy_list({ key = kind, gap = "md" }, rows)
end

local function find_request(ctx: ScreenCtx, kind: Kind, key: string): Request?
	local data = data_for(ctx, kind)
	if not data then
		return nil
	end
	local day, minute = time.ist_day_and_minute(ctx.now_ms)
	for _, request in requests_of(kind, data, day * 1440 + minute, day) do
		if request.key == key then
			return request
		end
	end
	return nil
end

local function kind_of(id: string?): Kind?
	for _, kind in KINDS do
		if kind.id == id then
			return kind.id
		end
	end
	return nil
end

--- What the form's controls send.
local function edit(form: Form, event: UiEvent): Form?
	local next = table.clone(form)
	next.failed = nil
	if event.type == "text" then
		local name = event.action.name
		if name == "place" then
			next.place = string.sub(event.value, 1, 200)
		elseif name == "purpose" then
			next.purpose = string.sub(event.value, 1, 200)
		elseif name == "contact" then
			next.contact = string.sub(string.gsub(event.value, "%D", ""), 1, 10)
		else
			return nil
		end
	elseif event.type == "number" then
		local name, value = event.action.name, math.floor(event.value)
		if name == "leave_day" then
			-- The return moves with the leaving day, as long as the trip was.
			next.back_day = math.max(form.back_day + value - form.leave_day, value)
			next.leave_day = value
		elseif name == "back_day" then
			next.back_day = value
		elseif name == "leave_minute" then
			next.leave_minute = value
		elseif name == "back_minute" then
			next.back_minute = value
		else
			return nil
		end
	elseif event.type == "action" then
		local name, arg = event.action.name, event.action.arg
		if name == "weekend_day" and arg then
			next.day = tonumber(arg)
		elseif name == "spot" and arg then
			next.spot = arg
		elseif name == "slot" and arg then
			next.slot = arg
		else
			return nil
		end
	else
		return nil
	end
	return next
end

return screen({
	id = "outings",
	title = "Outing",
	icon = "door-open",
	group = "campus",
	pages = { "general_outing", "weekend_outing", "vacation_outing" },

	init = function(_ctx: ScreenCtx): State
		return { tab = "general", busy = {}, sent = 0, older = {} }
	end,

	update = function(state: State, event: UiEvent, ctx: ScreenCtx): (State, { Effect }?)
		local next = table.clone(state)
		local form = state.form
		if event.type == "select" then
			local kind = kind_of(event.id)
			if kind then
				log.info("tab", { tab = kind, by = if event.action.name == "swipe" then "swipe" else "tap" })
				next.tab = kind
				return next, nil
			end
			return state, nil
		elseif event.type == "refresh" then
			return state, { refresh(state.tab) }
		elseif event.type == "effect_done" then
			if event.id == state.sending then
				next.sending = nil
				local kind = kind_of(string.match(event.id, "^apply:(%a+):") :: string?) or state.tab
				if event.ok then
					-- VTOP took it: the request shows once the list is read again.
					log.info("applied", { kind = kind })
					next.form = nil
					return next, { haptic("confirm"), toast("Request sent", "VTOP has your request.", "success"), refresh(kind) }
				end
				log.warn("apply failed", { kind = kind })
				if form then
					local failed = table.clone(form)
					failed.failed = event.error or NOT_CONFIRMED
					next.form = failed
				end
				return next, { haptic("reject"), refresh(kind) }
			end
			local at = table.find(state.busy, event.id)
			if not at then
				return state, nil
			end
			next.busy = table.clone(state.busy)
			table.remove(next.busy, at)
			local kind = kind_of(string.match(event.id, "^%a+:(%a+):") :: string?) or state.tab
			if string.sub(event.id, 1, 7) == "cancel:" then
				return next,
					if event.ok
						then { toast("Request cancelled", nil, "success"), refresh(kind) }
						else { toast("Couldn't cancel", event.error or NOT_CONFIRMED, "danger"), refresh(kind) }
			end
			return next, if event.ok then nil else { toast("Couldn't save the pass", event.error, "danger") }
		end

		if form then
			local edited = edit(form, event)
			if edited then
				next.form = edited
				return next, nil
			end
		end
		if event.type ~= "action" then
			return state, nil
		end
		local name, arg = event.action.name, event.action.arg
		if name == "new" then
			local kind = kind_of(arg)
			local data = if kind then data_for(ctx, kind) else nil
			if not kind or not data or data.student == nil then
				return state, nil
			end
			log.info("form open", { kind = kind })
			next.form = new_form(kind, data, ctx)
			return next, nil
		elseif name == "close" then
			next.form = nil
			return next, nil
		elseif name == "retry" then
			local kind = kind_of(arg)
			return state, if kind then { refresh(kind) } else nil
		elseif name == "older" then
			local kind = kind_of(arg)
			if kind and not table.find(state.older, kind) then
				next.older = table.clone(state.older)
				table.insert(next.older, kind)
				return next, nil
			end
			return state, nil
		elseif name == "send" and form then
			-- The demo has no VTOP to send to; nothing may look sent.
			if ctx.demo or state.sending then
				return state, if ctx.demo then { toast("Not in the demo", DEMO, "neutral") } else nil
			end
			local data = data_for(ctx, form.kind)
			if not data then
				return state, nil
			end
			local problems = problems_for(form, data, ctx)
			if has_problem(problems) then
				local tried = table.clone(form)
				tried.tried = true
				next.form = tried
				return next, { haptic("reject") }
			end
			next.sent = state.sent + 1
			local id = `apply:{form.kind}:{next.sent}`
			next.sending = id
			log.info("apply", { kind = form.kind })
			return next, { apply_effect(id, form, data) }
		elseif name == "cancel" and arg then
			if ctx.demo then
				return state, { toast("Not in the demo", DEMO, "neutral") }
			end
			local request = find_request(ctx, state.tab, arg)
			if not request or request.cancel_id == "" then
				return state, nil
			end
			local id = `cancel:{state.tab}:{request.cancel_id}`
			if table.find(state.busy, id) then
				return state, nil
			end
			next.busy = table.clone(state.busy)
			table.insert(next.busy, id)
			log.info("cancel", { kind = state.tab })
			return next, { cancel_effect(id, state.tab, request) }
		elseif name == "pass" and arg then
			local id = `pass:{state.tab}:{arg}`
			if table.find(state.busy, id) then
				return state, nil
			end
			next.busy = table.clone(state.busy)
			table.insert(next.busy, id)
			log.info("pass", { kind = state.tab })
			return next,
				{ { type = "download_file", id = id, path = pass_path(state.tab, arg), name = `Outing pass {arg}` } :: Effect }
		end
		return state, nil
	end,

	view = function(state: State, ctx: ScreenCtx): UiNode
		local options: { ChoiceOption } = {}
		local lists: Children = {}
		for i, kind in KINDS do
			options[i] = { id = kind.id, label = kind.label, icon = kind.icon }
		end
		for i, kind in KINDS do
			local cards = if kind.id ~= state.tab then SIDE_REQUESTS
				elseif table.find(state.older, kind.id) then MAX_REQUESTS
				else SHOWN_REQUESTS
			lists[i] = tab_list(kind.id, state, ctx, cards)
		end
		return ui.column({ gap = "none" }, {
			ui.page({ pull_to_refresh = true, grow = true }, {
				ui.column({ gap = "sm", grow = true }, {
					ui.connected_choice({
						options = options,
						selected = state.tab,
						label_on_selected = true,
						pager = "kinds",
						on_select = "tab",
					}),
					ui.pager({ key = "kinds", selected = state.tab, on_select = "swipe", grow = true }, lists),
				}),
			}),
			if state.form then form_sheet(state.form, state, ctx) else false,
		})
	end,
})
