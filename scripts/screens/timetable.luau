--!strict
-- Timetable: Agenda (week strip + day pager + focus card + calendar/exam awareness + attendance
-- pills + week ahead + attendance watch) and Weekly overview, with a class detail sheet that links
-- to Attendance detail and the native Faculty sheet.

-- `import` is untyped, so these repeat what this screen reads of `shared/*`.
type ClassSlot = {
	day: number,
	start: number,
	["end"]: number,
	code: string,
	key: string,
	name: string,
	kind: "theory" | "lab",
	slot: string,
	room: string,
	block: string,
	faculty: string,
	credits: number?,
}
type Meeting = { day: number, slot: ClassSlot }
type Data = { slots: { any }, courses: { any }?, semester_id: string, update_time: number }
type Timetable = {
	slots: (data: Data) -> { ClassSlot },
	weekday_slots: (all: { ClassSlot }, weekday: number) -> { ClassSlot },
	live_next: (all: { ClassSlot }, today: number, minute: number) -> (Meeting?, Meeting?),
	day_bar: (day: { ClassSlot }, clock: boolean?, from: number?, to: number?) -> SpanBarProps?,
}
local timetable: Timetable = import("shared/timetable")

type AttBand = "safe" | "edge" | "low" | "debarred" | "none"
type AttCourse = {
	key: string,
	code: string,
	name: string,
	kind: "theory" | "lab",
	attended: number,
	total: number,
	percent: number,
	safe: boolean,
	can_skip: number,
	must_attend: number,
	advice: string,
	band: AttBand,
	debarred: boolean,
}
type Attendance = {
	TONES: { [AttBand]: Tone },
	courses: (data: any) -> { AttCourse },
	percent_label: (percent: number) -> string,
}
local attendance_lib: Attendance = import("shared/attendance")

type ExamPaper = {
	key: string,
	code: string,
	name: string,
	kind: string,
	day: number?,
	start: number?,
	["end"]: number?,
	venue: string?,
	done: boolean,
}
type ExamGroup = { name: string, papers: { ExamPaper } }
type ExamsLib = {
	groups: (data: any, today: number, minute: number) -> ({ ExamGroup }, number?),
}
local exams_lib: ExamsLib = import("shared/exams")

type RawCalEntry = { date: string, kind: string, group: string, note: string }
type CalData = { entries: { RawCalEntry } }
type CalMark = "exam" | "lab_fat" | "holiday" | "no_classes" | "special" | "classes"
type CalDay = { mark: CalMark, title: string, named: boolean, day_order: number? }

type FacultyEntry = { emp_id: string, name: string, designation: string, school: string }
type FacultyData = { entries: { FacultyEntry } }

type DayPaper = { exam: string, course: string, code: string, start: number?, venue: string? }
type UpcomingExam = { name: string, day: number }

type State = {
	--- The semester the rest is about: another one starts over, on today.
	semester: string?,
	--- `"agenda"` or `"week"`.
	mode: string?,
	--- Week offset from this week's Monday (0..3).
	week: number?,
	--- The day picked, nil for today.
	day: number?,
	--- The key of the class whose sheet is up.
	open: string?,
	--- Employee id of the native faculty sheet, if opened from a class sheet.
	faculty_id: string?,
}

--- A class with a key no other has, as VTOP may list one twice.
type Class = { last: boolean?, posted: string?, key: string, slot: ClassSlot, clash: boolean, lab_fat: boolean, off: boolean }
type Phase = "done" | "now" | "next" | "later"

local WEEKDAYS = { "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday" }
local SHORT_DAYS = { "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun" }
local MONTHS = {
	"January",
	"February",
	"March",
	"April",
	"May",
	"June",
	"July",
	"August",
	"September",
	"October",
	"November",
	"December",
}
local MAX_WEEK_OFFSET = 3
--- Free time shorter than this is only a walk to the next room.
local MIN_BREAK = 20
local MAX_WATCH = 4

-- The engine refuses a tree over 1,500 nodes. Budget the selected day first, then sibling days.
local MAX_NODES = 1500
local FRAME_NODES = 85
local DAY_NODES = 42
local LINE_NODES = 4
local CARD_NODES = 9

local CAL_RANK: { [CalMark]: number } = {
	exam = 1,
	lab_fat = 2,
	holiday = 3,
	no_classes = 4,
	special = 5,
	classes = 6,
}
local EXAM_WORDS = { cat = true, fat = true, exam = true, exams = true, assessment = true, test = true }
local ROMAN = { "I", "II", "III", "IV" }
local FACULTY_TITLES = { dr = true, prof = true, professor = true, mr = true, mrs = true, ms = true, shri = true, smt = true }

local function data_of(ctx: ScreenCtx): Data?
	local page = ctx.pages.timetable
	return if page and page.status == "ready" then page.data else nil
end

local function page_data(ctx: ScreenCtx, name: string): any?
	local page = ctx.pages[name]
	return if page and page.status == "ready" and type(page.data) == "table" then page.data else nil
end

local function settled(state: State, ctx: ScreenCtx): State
	return if state.semester == ctx.semester then state else { semester = ctx.semester, mode = state.mode }
end

local function trim(s: string): string
	return (string.match(s, "^%s*(.-)%s*$") or "")
end

-- Words & dates ---------------------------------------------------------------------------------

local clock24h = false
local function clock(minutes: number): string
	if clock24h then return string.format("%02d:%02d", minutes // 60, minutes % 60) end
	local h = minutes // 60
	return string.format("%d:%02d %s", if h % 12 == 0 then 12 else h % 12, minutes % 60, if h < 12 then "AM" else "PM")
end

local function span(from: number, to: number): string
	return `{clock(from)} – {clock(to)}`
end

local function length(minutes: number): string
	local h, m = minutes // 60, minutes % 60
	return if h == 0 then `{m} min` elseif m == 0 then `{h} hr` else `{h} hr {m} min`
end

local function compact_minutes(minutes: number): string
	if minutes <= 0 then
		return "now"
	end
	local h, m = minutes // 60, minutes % 60
	return if h == 0 then `{m}m` elseif m == 0 then `{h}h` else `{h}h {m}m`
end

local function short_date(day: number): string
	local _, month, date = time.civil_date(day)
	return `{date} {MONTHS[month]:sub(1, 3)}`
end

local function day_short_date(day: number): string
	local _, month, date = time.civil_date(day)
	return `{SHORT_DAYS[time.weekday(day)]} {date} {MONTHS[month]:sub(1, 3)}`
end

local function joined(parts: { string }): string
	local some: { string } = {}
	for _, part in parts do
		if part ~= "" then
			table.insert(some, part)
		end
	end
	return table.concat(some, " · ")
end

local function name_of(slot: ClassSlot): string
	return if slot.name ~= "" then slot.name else slot.code
end

local function tone_of(slot: ClassSlot): Tone
	return if slot.kind == "lab" then "lab" else "accent"
end

local function place_of(slot: ClassSlot): string
	return joined({ if slot.room ~= "" then `Room {slot.room}` else "", slot.block })
end

-- Attendance & faculty enrichment ---------------------------------------------------------------

local function attendance_index(ctx: ScreenCtx): ({ AttCourse }, { [string]: AttCourse })
	if not ctx.insights then
		return {}, {}
	end
	local raw = page_data(ctx, "attendance")
	if not raw then
		return {}, {}
	end
	local list = attendance_lib.courses(raw)
	local by_key: { [string]: AttCourse } = {}
	local by_code: { [string]: AttCourse } = {}
	for _, course in list do
		by_key[course.key] = course
		if not by_code[course.code] then
			by_code[course.code] = course
		end
	end
	return list, by_key
end

--- A course with classes counted: one with none yet has nothing to show.
local function attendance_for(slot: ClassSlot, by_key: { [string]: AttCourse }): AttCourse?
	local course = by_key[slot.key] or by_key[`{slot.code}.{slot.kind}`]
	return if course and course.total > 0 then course else nil
end

local function normalize_faculty(name: string): string
	local words: { string } = {}
	for word in string.gmatch(string.lower(name), "%a+") do
		if not FACULTY_TITLES[word] then
			table.insert(words, word)
		end
	end
	return table.concat(words, " ")
end

local function match_faculty(ctx: ScreenCtx, name: string): FacultyEntry?
	if name == "" then
		return nil
	end
	local raw = page_data(ctx, "faculty") :: FacultyData?
	if not raw or not raw.entries then
		return nil
	end
	local target = normalize_faculty(name)
	if target == "" then
		return nil
	end
	local partial: FacultyEntry? = nil
	for _, entry in raw.entries do
		local norm = normalize_faculty(entry.name)
		if norm == target then
			return entry
		end
		if not partial and norm ~= "" and (string.find(norm, target, 1, true) or string.find(target, norm, 1, true)) then
			partial = entry
		end
	end
	return partial
end

-- Calendar & exam intelligence ------------------------------------------------------------------

local function parse_cal_date(raw: string): number?
	local a, b, c = string.match(trim(raw), "^(%d+)%-([A-Za-z0-9]+)%-(%d+)$")
	if not a or not b or not c then
		return nil
	end
	local day_n: number?
	local month_n: number?
	local year_n: number?
	if #a == 4 then
		year_n, month_n, day_n = tonumber(a), tonumber(b) or time.parse_month(b), tonumber(c)
	else
		day_n, month_n, year_n = tonumber(a), tonumber(b) or time.parse_month(b), tonumber(c)
	end
	if not day_n or not month_n or not year_n or month_n < 1 or month_n > 12 or day_n < 1 then
		return nil
	end
	local dim = time.days_in_month(year_n, month_n)
	if not dim or day_n > dim then
		return nil
	end
	return time.day_number(day_n, month_n, year_n)
end

local function is_exam_word(kind: string, note: string): boolean
	for word in kind:gmatch("%w+") do
		if EXAM_WORDS[word] then
			return true
		end
	end
	return kind:sub(1, 3) == "cat" or note:find("exam", 1, true) ~= nil
end

local function clean_exam_name(raw: string): string
	local lower = raw:lower()
	if lower == "final assessment test" or lower == "fat" then
		return "FAT"
	end
	local n = lower:match("^cat[%s%-]*(%d)$")
	if n then
		return "CAT-" .. (ROMAN[tonumber(n) :: number] or n)
	end
	local r = lower:match("^cat[%s%-]*([ivx]+)$")
	if r then
		return "CAT-" .. r:upper()
	end
	return trim(raw)
end

local function detect_day_order(kind: string, note: string): number?
	local combined = string.lower(`{kind} {note}`)
	if not (combined:find("day order", 1, true) or combined:find("timetable", 1, true) or combined:find("follow", 1, true)) then
		return nil
	end
	for i, name in WEEKDAYS do
		if combined:find(name:lower(), 1, true) then
			return i
		end
	end
	return nil
end

local function classify_cal_entry(raw: RawCalEntry): (CalMark, string, boolean, number?)
	local kind_raw = trim(raw.kind)
	local note_raw = trim(raw.note)
	local kind = kind_raw:lower()
	local note = note_raw:lower()
	local day_order = detect_day_order(kind_raw, note_raw)

	if kind:find("lab", 1, true) and (kind:find("fat", 1, true) or note:find("fat", 1, true)) then
		return "lab_fat", "Lab FAT", true, day_order
	end
	if is_exam_word(kind, note) then
		local title = if kind_raw ~= "" then clean_exam_name(kind_raw) else "Exam"
		return "exam", title, true, day_order
	end
	if kind:find("holiday", 1, true) or note:find("holiday", 1, true) then
		local named = note_raw ~= "" and note ~= "holiday" and note ~= "-"
		local title = if named then note_raw else "Holiday"
		return "holiday", title, named, nil
	end
	if kind:find("no instructional", 1, true) or kind:find("no class", 1, true) or note:find("no class", 1, true) then
		local title = if note_raw ~= "" and note ~= "-" then note_raw else "No classes"
		return "no_classes", title, note_raw ~= "" and note ~= "-", nil
	end
	if kind:find("instructional", 1, true) or kind:find("working", 1, true) then
		local title = if note_raw ~= "" and note ~= "-" then note_raw else kind_raw
		return "classes", title, false, day_order
	end
	local title = if note_raw ~= "" and note ~= "-" then note_raw elseif kind_raw ~= "" then kind_raw else "Event"
	return "special", title, true, day_order
end

local function calendar_index(ctx: ScreenCtx): { [number]: CalDay }
	if not ctx.insights then
		return {}
	end
	local raw = page_data(ctx, "calendar") or page_data(ctx, "academic_calendar")
	if not raw or not (raw :: CalData).entries then
		return {}
	end
	local out: { [number]: CalDay } = {}
	for _, entry in (raw :: CalData).entries do
		local d = parse_cal_date(entry.date)
		if not d then
			continue
		end
		local mark, title, named, day_order = classify_cal_entry(entry)
		local prev = out[d]
		if not prev or CAL_RANK[mark] < CAL_RANK[prev.mark] then
			out[d] = {
				mark = mark,
				title = title,
				named = named,
				day_order = day_order or (if prev then prev.day_order else nil),
			}
		elseif day_order and not prev.day_order then
			prev.day_order = day_order
		end
	end
	return out
end

local function exams_index(ctx: ScreenCtx, today: number, minute: number): ({ [number]: { DayPaper } }, UpcomingExam?)
	if not ctx.insights then
		return {}, nil
	end
	local raw = page_data(ctx, "exams") or page_data(ctx, "exam_schedule")
	if not raw then
		return {}, nil
	end
	local groups = exams_lib.groups(raw, today, minute)
	local by_day: { [number]: { DayPaper } } = {}
	local upcoming: UpcomingExam? = nil
	for _, group in groups do
		for _, paper in group.papers do
			if not paper.day then
				continue
			end
			local bucket = by_day[paper.day]
			if not bucket then
				bucket = {}
				by_day[paper.day] = bucket
			end
			table.insert(bucket, {
				exam = group.name,
				course = if paper.name ~= "" then paper.name else paper.code,
				code = paper.code,
				start = paper.start,
				venue = paper.venue,
			})
			if paper.day > today and (not upcoming or paper.day < upcoming.day) then
				upcoming = { name = group.name, day = paper.day }
			end
		end
	end
	return by_day, upcoming
end

local function remaining_class_days(cal: { [number]: CalDay }, from_day: number): number
	local count = 0
	for day, info in cal do
		if day > from_day and (info.mark == "classes" or info.mark == "lab_fat") then
			count += 1
		end
	end
	return count
end

-- The week --------------------------------------------------------------------------------------

local function classes_of(slots: { ClassSlot }, cal: CalDay?, has_papers: boolean): { Class }
	local day_off = has_papers or (cal ~= nil and (cal.mark == "holiday" or cal.mark == "no_classes" or cal.mark == "exam"))
	local is_lab_fat_day = cal ~= nil and cal.mark == "lab_fat"
	local classes: { Class } = {}
	local repeats: { [string]: number } = {}
	for i, slot in slots do
		local key = `{slot.day}.{slot.start}.{slot.key}`
		local nth = (repeats[key] or 0) + 1
		repeats[key] = nth
		local clash = false
		if not day_off then
			for j, other in slots do
				clash = clash or (i ~= j and slot.start < other["end"] and other.start < slot["end"])
			end
		end
		table.insert(classes, {
			key = if nth == 1 then key else `{key}.{nth}`,
			slot = slot,
			clash = clash,
			lab_fat = is_lab_fat_day and slot.kind == "lab",
			off = day_off,
		})
	end
	return classes
end

type Day = {
	day: number,
	is_today: boolean,
	cal: CalDay?,
	papers: { DayPaper },
	day_off: boolean,
	slots: { ClassSlot },
	meeting_slots: { ClassSlot },
	classes: { Class },
	phases: { Phase },
	current: Class?,
	next: Class?,
	--- How many meeting classes have not ended.
	left: number,
	--- True when every meeting class for this day has ended.
	done: boolean,
}

local function day_of(
	all: { ClassSlot },
	day: number,
	today: number,
	minute: number,
	cal_map: { [number]: CalDay },
	exam_map: { [number]: { DayPaper } }
): Day
	local cal = cal_map[day]
	local papers = exam_map[day] or {}
	local weekday = if cal and cal.day_order then cal.day_order else time.weekday(day)
	local slots = timetable.weekday_slots(all, weekday)
	local classes = classes_of(slots, cal, #papers > 0)
	local day_off = #papers > 0 or (cal ~= nil and (cal.mark == "holiday" or cal.mark == "no_classes" or cal.mark == "exam"))
	local meeting_slots: { ClassSlot } = if day_off then {} else slots
	local view: Day = {
		day = day,
		is_today = day == today,
		cal = cal,
		papers = papers,
		day_off = day_off,
		slots = slots,
		meeting_slots = meeting_slots,
		classes = classes,
		phases = {},
		left = 0,
		done = false,
	}
	for i, class in classes do
		if class.off then
			view.phases[i] = "done"
			continue
		end
		local slot = class.slot
		local phase: Phase = "later"
		if day < today or (day == today and slot["end"] <= minute) then
			phase = "done"
		elseif day == today and slot.start <= minute then
			phase = "now"
			view.current = view.current or class
		elseif not view.next then
			phase = if day == today then "next" else "later"
			view.next = class
		end
		if phase ~= "done" then
			view.left += 1
		end
		view.phases[i] = phase
	end
	view.done = #meeting_slots > 0 and view.left == 0
	return view
end

-- A day -----------------------------------------------------------------------------------------

--- As the attendance screen tones a course: below 75%, at the edge, or with room to skip.
local function att_tone(course: AttCourse): Tone
	return if not course.safe then "danger" elseif course.can_skip == 0 then "warning" else "success"
end

local function skip_hint(course: AttCourse): string
	return if not course.safe then `need {course.must_attend}` elseif course.can_skip == 0 then "don't skip" else `skip {course.can_skip}`
end

--- A course's attendance as a small ring, its percent and (with skip advice on) what to do.
local function ring(course: AttCourse, show_skip: boolean, backed: boolean): UiNode
	return ui.ring_label({
		label = `{math.round(course.percent)}%`,
		hint = if show_skip then skip_hint(course) else nil,
		value = course.percent / 100,
		tone = att_tone(course),
		backed = backed,
		said = `{math.round(course.percent)}% attendance{if show_skip then `, {skip_hint(course)}` else ""}`,
	})
end

--- A section's title and, at its end, a count.
local function section_title(key: string, title: string, trailing: string?): UiNode
	return ui.row({ key = key, align = "center", pad = { start = 4, top = 24, ["end"] = 4, bottom = 10 } }, {
		ui.text({ text = title, style = "title_medium", emphasized = true, heading = true, nums = false, grow = true }),
		trailing and ui.text({ text = trailing, style = "label_large", tone = "neutral" }),
	})
end

--- What the calendar says of a day, as a chip beside its name. Plain "Holiday" Sundays and "No
--- instructional day" Mondays say nothing new, so only named days get one.
local function day_note(view: Day, ctx: ScreenCtx): (string?, boolean)
	local cal = view.cal
	local info = ctx.analytics[`day.{view.day}`]
	local note: string? = nil
	if #view.meeting_slots > 0 and info and info.last_class_day then
		note = "Last class day"
	elseif view.day_off and #view.classes > 0 and cal then
		note = if cal.title ~= "" then cal.title else nil
	elseif not cal or cal.mark == "classes" or not cal.named then
		note = nil
	elseif cal.mark == "lab_fat" then
		local fats = false
		for _, class in view.classes do
			fats = fats or class.lab_fat
		end
		note = if fats and cal.title ~= "" then cal.title else nil
	else
		note = if cal.title ~= "" then cal.title else nil
	end
	return note, cal ~= nil and cal.mark == "lab_fat" and note ~= nil and note == cal.title
end

local function heading(view: Day, ctx: ScreenCtx): UiNode
	local _, month, date = time.civil_date(view.day)
	local weekday = WEEKDAYS[time.weekday(view.day)]
	local bar = timetable.day_bar(view.meeting_slots, view.is_today)
	local summary = `{date} {MONTHS[month]}`
	if bar then
		summary = `{summary}  ·  {span(bar.from, bar.to)}`
	end
	local note, lab_fat = day_note(view, ctx)
	return ui.column({ key = "heading", gap = "none", pad = { x = 4, bottom = 16 } }, {
		ui.row({ gap = "sm", align = "center" }, {
			ui.column({ gap = "none", grow = true }, {
				ui.row({ gap = "sm", align = "center" }, {
					ui.text({
						text = if view.is_today then "Today" else weekday,
						style = "display_small",
						emphasized = true,
						max_lines = 1,
						nums = false,
					}),
					note and ui.badge({
						label = note,
						tone = if lab_fat then "warning" else "accent",
						icon = if lab_fat then "flask-conical" else nil,
						chip = true,
					}),
				}),
				ui.text({
					text = if view.is_today then `{weekday}, {summary}` else summary,
					style = "body_medium",
					tone = "neutral",
					max_lines = 1,
				}),
			}),
			not view.is_today and ui.button({ label = "Today", style = "tonal", small = true, icon = "undo-2", on_press = "today" }),
		}),
		bar and ui.spacer({ size = 12 }),
		bar and ui.span_bar(bar),
	})
end

local function day_label(day: number, today: number): string
	local ahead = day - today
	if ahead == 1 then
		return "Tomorrow"
	elseif ahead >= 2 and ahead <= 6 then
		return WEEKDAYS[time.weekday(day)]
	end
	return day_short_date(day)
end

--- What is on now, or comes next that day. Only today's has a clock to count down.
local function focus(
	view: Day,
	class: Class,
	today: number,
	minute: number,
	att_map: { [string]: AttCourse },
	insights: boolean,
	show_skip: boolean
): UiNode
	local slot = class.slot
	local live = view.current == class
	local after = if live then view.next else nil
	local att = if insights and not class.lab_fat then attendance_for(slot, att_map) else nil
	local first = view.meeting_slots[1]
	local eyebrow = if live
		then "Now"
		elseif not view.is_today then `First class · {day_label(view.day, today)}`
		elseif first and minute < first.start then "First class"
		else "Next"
	local last = insights and class.last == true
	local clash = insights and class.clash
	local tinted = live or view.is_today
	-- A line under the title: faded ink on a tint, the muted grey on a plain card.
	local function second(props: { [string]: any }): UiNode
		props.tone = if tinted then nil else "neutral"
		props.alpha = if tinted then 0.82 else nil
		return ui.text(props :: any)
	end
	local tags = (class.lab_fat or last or clash) and ui.row({ key = "tags", gap = "sm", wrap = true, align = "center" }, {
		class.lab_fat and ui.badge({ label = "Lab FAT", tone = "warning", icon = "flask-conical", chip = true }),
		last and ui.badge({ label = "Last class", tone = "accent", chip = true }),
		clash and ui.badge({ label = "Clash", tone = "danger", icon = "triangle-alert", chip = true }),
	})
	-- On the tinted fills the pill sits on the surface, so its tone stays readable.
	local pill = if att then ring(att, show_skip, view.is_today) else false
	local upcoming = after and after.slot
	return ui.column({
		key = "focus",
		gap = "none",
		frame = {
			fill = if live then "accent" elseif view.is_today then nil else "low",
			tone = if not live and view.is_today then "accent" else nil,
			shape = "extra_large_increased",
			inset = 20,
			on_press = { name = "open", arg = class.key },
		},
	}, {
		if live
			then ui.badge({ key = "eyebrow", label = eyebrow, inverse = true })
			else ui.badge({ key = "eyebrow", label = eyebrow, tone = "accent", chip = true, solid = view.is_today }),
		ui.spacer({ key = "s1", size = 10 }),
		ui.row({ key = "head", align = "start", gap = "none" }, {
			ui.column({ key = "words", gap = "none", grow = true }, {
				ui.text({ key = "title", text = name_of(slot), style = "headline_small", emphasized = true, max_lines = 3, nums = false }),
				ui.spacer({ key = "s", size = 4 }),
				second({ key = "detail", text = `{span(slot.start, slot["end"])} · {length(slot["end"] - slot.start)}`, style = "body_medium" }),
				slot.faculty ~= "" and second({ key = "note", text = slot.faculty, style = "body_medium", max_lines = 1, nums = false }),
				(tags or pill) and ui.column({ key = "extra", space = 10, pad = { top = 10 } }, { tags, pill }),
			}),
			ui.spacer({ key = "s", size = 12 }),
			ui.medallion({
				key = "room", value = slot.room, caption = slot.block, label = `Room {slot.room}, {slot.block}`, large = live,
				fill = if live then "ink" elseif view.is_today then "surface" else "highest",
			}),
		}),
		-- On reaching it the screen draws again, so the next class takes its place.
		view.is_today and ui.spacer({ key = "s2", size = 16 }),
		view.is_today and ui.countdown({
			key = "countdown",
			at_ms = time.ist_unix_ms(view.day, if live then slot["end"] else slot.start),
			ends = live,
			on_reached = "boundary",
		}),
		live and ui.spacer({ key = "s3", size = 12 }),
		live and ui.progress_bar({
			key = "live", value = 0, from_ms = time.ist_unix_ms(view.day, slot.start), to_ms = time.ist_unix_ms(view.day, slot["end"]),
		}),
		upcoming ~= nil and ui.spacer({ key = "s4", size = 14 }),
		upcoming ~= nil and ui.row({
			key = "next",
			align = "center",
			gap = "none",
			frame = {
				fill = "veil", shape = "large_increased", inset = { x = 14, y = 12 },
				on_press = { name = "open", arg = (after :: Class).key }, label = `Open {name_of(upcoming)}`,
			},
		}, {
			ui.column({ key = "words", gap = "none", grow = true }, {
				ui.text({ key = "label", text = "Up next", style = "label_medium", nums = false }),
				ui.text({ key = "title", text = name_of(upcoming), style = "title_small", emphasized = true, max_lines = 1, nums = false }),
				ui.text({ key = "detail", text = `{clock(upcoming.start)} · Room {upcoming.room}`, style = "body_small", max_lines = 1 }),
			}),
			ui.spacer({ key = "s", size = 8 }),
			ui.text({
				key = "value", style = "label_large", emphasized = true,
				text = if upcoming.start <= minute then "now" else `in {compact_minutes(upcoming.start - minute)}`,
			}),
		}),
	})
end

local MARKS: { [string]: { tone: Tone?, icon: Icon, word: string } } = {
	Present = { tone = "success", icon = "check", word = "present" },
	OnDuty = { tone = "accent", icon = "flag", word = "on duty" },
	Absent = { tone = "danger", icon = "x", word = "absent" },
	Other = { tone = "neutral", icon = "minus", word = "other" },
}

--- A day whose classes are over, with what attendance says of each.
local function day_summary(view: Day, insights: boolean): UiNode
	local marks: { { tone: Tone?, icon: Icon } } = {}
	local said: { string } = {}
	local counts = { Present = 0, OnDuty = 0, Absent = 0, Other = 0, none = 0 }
	local fats = 0
	for _, class in view.classes do
		if class.off then
			continue
		end
		if class.lab_fat then
			fats += 1
			table.insert(marks, { tone = "warning", icon = "flask-conical" })
			table.insert(said, `{name_of(class.slot)}, Lab FAT`)
		else
			local mark = class.posted and MARKS[class.posted]
			counts[if mark then class.posted :: string else "none"] += 1
			table.insert(marks, if mark then { tone = mark.tone, icon = mark.icon } else { icon = "ellipsis" })
			table.insert(said, `{name_of(class.slot)}, {if mark then mark.word else "not posted"}`)
		end
	end
	local legend: { { count: number, label: string, tone: Tone? } } = {}
	for _, item in {
		{ count = counts.Present, label = "present", tone = "success" },
		{ count = counts.OnDuty, label = "on duty", tone = "accent" },
		{ count = counts.Absent, label = "absent", tone = "danger" },
		{ count = fats, label = if fats == 1 then "Lab FAT" else "Lab FATs", tone = "warning" },
		{ count = counts.none, label = "not posted yet" },
	} :: { { count: number, label: string, tone: Tone? } } do
		if item.count > 0 then
			table.insert(legend, item)
		end
	end
	local count = #view.meeting_slots
	-- The marks share the card's width: past nine or so they close up and their icons shrink.
	local gap = if #marks > 9 then 2 else 3
	local icon = math.min(18, math.floor(300 / math.max(#marks, 1)) - gap - 8)
	local strip: { UiNode } = {}
	for i, mark in marks do
		local tone = mark.tone
		table.insert(strip, ui.icon({
			key = tostring(i),
			icon = mark.icon,
			size = if icon > 8 then icon else nil,
			tone = if tone then nil else "neutral",
			grow = true,
			frame = {
				fill = if tone == nil then "highest" elseif tone == "accent" then "accent" else nil,
				tone = if tone and tone ~= "accent" then tone else nil,
				solid = true,
				height = 46,
				center = true,
			},
		}))
	end
	local pills: { UiNode } = {}
	for _, item in legend do
		table.insert(pills, ui.text({
			key = item.label,
			style = "label_large",
			size = 12.5,
			tone = if item.tone then nil else "neutral",
			runs = { { text = tostring(item.count), weight = "extra_bold", size = 14 }, { text = ` {item.label}` } },
			frame = { tone = item.tone, fill = if item.tone then nil else "high", shape = "pill", inset = { start = 10, ["end"] = 12, top = 6, bottom = 6 } },
		}))
	end
	return ui.column({ key = "focus", gap = "none", frame = { fill = "low", shape = "extra_large_increased", inset = { x = 18, y = 20 } } }, {
		ui.row({ key = "head", align = "center", gap = "none" }, {
			ui.text({
				key = "title", text = if view.is_today then "Done\nfor today" else "Classes\ndone",
				style = "display_small", emphasized = true, leading = 1.04, nums = false, grow = true,
			}),
			ui.column({ key = "count", gap = "none", align = "center", frame = { fill = "high", shape = "cookie", width = 78, height = 78, center = true } }, {
				ui.text({ key = "n", text = tostring(count), style = "headline_large", emphasized = true, size = 28, weight = "extra_bold", leading = 1 }),
				ui.text({ key = "word", text = if count == 1 then "class" else "classes", style = "label_small", tone = "neutral", nums = false }),
			}),
		}),
		insights and #strip > 0 and ui.row({
			key = "marks", space = gap, joined = { outer = 23, inner = 8 }, label = table.concat(said, "; "), pad = { top = 16, bottom = 14 },
		}, strip),
		insights and #pills > 0 and ui.row({ key = "legend", wrap = true, space = 6 }, pills),
	})
end

--- A day without classes: a holiday, an exam, or nothing on.
local function free_day_card(view: Day, countdown: string?): UiNode
	local papers = view.papers
	local exam = papers[1]
	local cal = view.cal
	local off = cal and (cal.mark == "holiday" or cal.mark == "no_classes" or cal.mark == "exam") and cal or nil
	local mark: CalMark? = if exam then "exam" elseif off then off.mark else nil
	local icon: Icon, tone: Tone = "sun-medium", "accent"
	if mark == "exam" then
		icon, tone = "pen-line", "warning"
	elseif mark == "holiday" then
		icon, tone = "party-popper", "success"
	elseif mark then
		icon = "calendar-off"
	end
	local title = if exam
		then exam.course .. (if #papers > 1 then ` +{#papers - 1} more` else "")
		elseif off then (if off.title ~= "" then off.title else "No classes")
		elseif #view.classes == 0 then "No classes"
		else "Free day"
	local eyebrow: string? = nil
	if mark == "holiday" then
		eyebrow = if cal and cal.named then "Holiday" else nil
	elseif mark == "exam" then
		eyebrow = if exam then joined({ exam.exam, if exam.start then clock(exam.start) else "" }) else "Exam · no classes"
	elseif mark then
		eyebrow = "No classes"
	end
	return ui.row({ key = "focus", align = "center", gap = "none", frame = { tone = tone, inset = 20 } }, {
		ui.icon({ key = "icon", icon = icon, size = 28, frame = { tone = tone, solid = true, shape = "hero_badge", width = 72, height = 72, center = true } }),
		ui.spacer({ key = "s", size = 16 }),
		ui.column({ key = "words", gap = "none", grow = true }, {
			eyebrow ~= nil and ui.badge({ key = "eyebrow", label = eyebrow, tone = tone, chip = true, solid = true }),
			eyebrow ~= nil and ui.spacer({ key = "s", size = 6 }),
			ui.text({ key = "title", text = title, style = "headline_small", emphasized = true, max_lines = 2, nums = false }),
			countdown ~= nil and ui.text({ key = "caption", text = countdown, style = "body_small", alpha = 0.85, max_lines = 1 }),
		}),
	})
end

--- The next seven days, one row a day and a run of days off as one.
local function week_ahead(
	from_day: number,
	monday0: number,
	all: { ClassSlot },
	today: number,
	minute: number,
	cal_map: { [number]: CalDay },
	exam_map: { [number]: { DayPaper } },
	ctx: ScreenCtx
): UiNode
	type AheadRow = { day: number, till: number?, title: string, detail: string, tone: Tone?, slots: { ClassSlot } }
	local rows: { AheadRow } = {}
	local min_start: number? = nil
	local max_end: number? = nil
	local function off_title(v: Day): string
		local named = v.cal and (v.cal.mark == "holiday" or v.cal.mark == "no_classes" or v.cal.mark == "exam")
		return if named and v.cal and v.cal.title ~= "" then v.cal.title else "No classes"
	end

	for d = from_day + 1, from_day + 7 do
		local v = day_of(all, d, today, minute, cal_map, exam_map)
		if #v.papers > 0 then
			-- A day with one of your papers is an exam day whatever the calendar says.
			local p = v.papers[1]
			local detail: { string } = {}
			if p.start then table.insert(detail, clock(p.start)) end
			if #v.papers > 1 then table.insert(detail, `+{#v.papers - 1} more`) end
			table.insert(rows, { day = d, title = `{p.exam} · {p.course}`, detail = table.concat(detail, "  ·  "), tone = "warning", slots = {} })
		elseif #v.meeting_slots > 0 then
			local first, last = v.meeting_slots[1].start, v.meeting_slots[1]["end"]
			local fats: { string } = {}
			for _, s in v.meeting_slots do
				first, last = math.min(first, s.start), math.max(last, s["end"])
			end
			for _, class in v.classes do
				if class.lab_fat and not table.find(fats, class.slot.code) then
					table.insert(fats, class.slot.code)
				end
			end
			min_start = if min_start then math.min(min_start, first) else first
			max_end = if max_end then math.max(max_end, last) else last
			local info = ctx.analytics[`day.{d}`]
			local detail = { span(first, last) }
			if #fats > 0 then table.insert(detail, `Lab FAT {table.concat(fats, ", ")}`) end
			if info and info.last_class_day then table.insert(detail, "Last class day") end
			local n = #v.meeting_slots
			table.insert(rows, { day = d, title = `{n} {if n == 1 then "class" else "classes"}`, detail = table.concat(detail, "  ·  "), slots = v.meeting_slots })
		else
			local title = off_title(v)
			local prev = rows[#rows]
			if prev and #prev.slots == 0 and prev.title == title and d - 1 == (prev.till or prev.day) then
				prev.till = d
			else
				local mark = v.cal and v.cal.mark
				table.insert(rows, {
					day = d,
					title = title,
					detail = if mark == "holiday" and v.cal and v.cal.named then "Holiday" else "",
					tone = if mark == "holiday" then "success" elseif mark == "exam" then "warning" else nil,
					slots = {},
				})
			end
		end
	end
	local last_day = monday0 + (MAX_WEEK_OFFSET + 1) * 7 - 1
	-- A run of days off that carries on past the week shows its real end (as far as the window goes).
	local tail = rows[#rows]
	if tail and #tail.slots == 0 then
		local till = tail.till or tail.day
		while till < last_day do
			local v = day_of(all, till + 1, today, minute, cal_map, exam_map)
			if not v.cal or #v.meeting_slots > 0 or off_title(v) ~= tail.title then break end
			till += 1
		end
		if till ~= tail.day then tail.till = till end
	end

	local list: { UiNode } = {}
	for _, r in rows do
		local spans = if #r.slots > 0 and min_start and max_end then timetable.day_bar(r.slots, false, min_start, max_end) else nil
		local detail = r.detail
		if r.till then
			detail = if detail ~= "" then `Till {day_short_date(r.till)}  ·  {detail}` else `Till {day_short_date(r.till)}`
		end
		local _, _, date = time.civil_date(r.day)
		local open = r.day >= monday0 and r.day <= last_day
		table.insert(list, ui.row({
			key = tostring(r.day),
			align = "center",
			gap = "none",
			frame = {
				inset = { x = 16, y = 8 },
				on_press = if open then { name = "jump", arg = tostring(r.day) } else nil,
				label = if open then `Open {WEEKDAYS[time.weekday(r.day)]}` else nil,
			},
		}, {
			ui.column({
				key = "date", gap = "none", align = "center",
				frame = { tone = r.tone, fill = if r.tone then nil else "high", shape = "icon_badge", width = 48, min_height = 48, center = true, inset = { y = 6 } },
			}, {
				ui.text({ key = "day", text = SHORT_DAYS[time.weekday(r.day)], style = "label_small", tone = if r.tone then nil else "neutral", nums = false }),
				ui.text({ key = "date", text = tostring(date), style = "title_medium", emphasized = true }),
			}),
			ui.spacer({ key = "s", size = 14 }),
			ui.column({ key = "words", gap = "none", grow = true }, {
				ui.text({ key = "title", text = r.title, style = "title_small", emphasized = true, max_lines = 1, nums = false }),
				detail ~= "" and ui.text({ key = "detail", text = detail, style = "body_small", tone = "neutral", max_lines = 1 }),
				spans ~= nil and ui.spacer({ key = "s", size = 4 }),
				spans ~= nil and ui.span_bar({ key = "bar", spans = spans.spans, from = min_start or 0, to = max_end or 1 }),
			}),
		}))
	end
	return ui.column({ key = "week_ahead", gap = "none" }, {
		section_title("title", "Week ahead", `{short_date(from_day + 1)} – {short_date(from_day + 7)}`),
		ui.column({ key = "days", gap = "none", frame = { fill = "low", inset = { y = 8 } } }, list),
	})
end

--- Courses near or under 75%, lowest first, on days without classes.
local function attendance_watch(all_att: { AttCourse }, show_skip: boolean): UiNode | false
	local counted: { AttCourse } = {}
	for _, c in all_att do
		if c.total > 0 then
			table.insert(counted, c)
		end
	end
	if #counted == 0 then
		return false
	end
	table.sort(counted, function(a: AttCourse, b: AttCourse)
		return a.percent < b.percent
	end)
	local watch: { AttCourse } = {}
	for _, c in counted do
		if not c.safe or (show_skip and c.can_skip == 0) then
			table.insert(watch, c)
		end
	end
	local function code(c: AttCourse): string
		return c.code .. (if c.kind == "lab" then " lab" else "")
	end
	type Watch = { value: number, tone: Tone, title: string, subtitle: string, trailing: string? }
	local rows: { Watch } = {}
	if #watch == 0 then
		local low = counted[1]
		table.insert(rows, {
			value = low.percent / 100, tone = att_tone(low), title = "All courses above 75%",
			subtitle = `Lowest: {code(low)} · {math.round(low.percent)}%`,
		})
	else
		for i = 1, math.min(#watch, MAX_WATCH) do
			local c = watch[i]
			local trailing = `{math.round(c.percent)}%`
			if show_skip then
				trailing ..= if not c.safe then ` · need {c.must_attend}` else " · don't skip"
			end
			table.insert(rows, { value = c.percent / 100, tone = att_tone(c), title = code(c), subtitle = c.name, trailing = trailing })
		end
	end
	local list: { UiNode } = {}
	for i, row in rows do
		table.insert(list, ui.row({ key = tostring(i), align = "center", gap = "none" }, {
			ui.ring({ key = "ring", value = row.value, tone = row.tone }),
			ui.spacer({ key = "s", size = 14 }),
			ui.column({ key = "words", gap = "none", grow = true }, {
				ui.text({ key = "title", text = row.title, style = "title_small", emphasized = true, max_lines = 1, nums = false }),
				ui.text({ key = "subtitle", text = row.subtitle, style = "body_small", tone = "neutral", max_lines = 1, nums = false }),
			}),
			row.trailing ~= nil and ui.spacer({ key = "s2", size = 8 }),
			row.trailing ~= nil and ui.text({ key = "trailing", text = row.trailing, style = "label_large", emphasized = true, tone = row.tone, deep = true }),
		}))
	end
	return ui.column({ key = "attendance_watch", gap = "none" }, {
		section_title("title", "Attendance", if #watch > 0 then `{#watch} to watch` else nil),
		ui.column({ key = "rows", space = 12, frame = { fill = "low", shape = "extra_large", inset = 16 } }, list),
	})
end

local function block_of(class: Class): TimeBlock
	local slot = class.slot
	return {
		start = slot.start, ["end"] = slot["end"], title = name_of(slot), subtitle = slot.code,
		value = slot.room, caption = slot.block, tone = if class.lab_fat then "warning" else tone_of(slot),
		prefix = if class.lab_fat then "LAB FAT " else nil,
		icon = if slot.kind == "lab" then "flask-conical" else nil,
		label = `{name_of(slot)}, {clock(slot.start)}, room {slot.room}`,
		on_press = { name = "open", arg = class.key },
	}
end

local POSTED = { Present = "Present", Absent = "Absent", OnDuty = "On duty", Other = "Marked" }

local function class_card(view: Day, i: number, minute: number, att: AttCourse?, insights: boolean, show_skip: boolean): UiNode
	local class = view.classes[i]
	local phase = view.phases[i]
	local before, after = view.classes[i - 1], view.classes[i + 1]
	-- Once the day is over its rows say how each went, so none of them fades.
	local shown = insights and view.done and not class.off and not class.lab_fat
	local tags: Children = {}
	if att then table.insert(tags, ring(att, show_skip, false)) end
	if shown then
		table.insert(tags, if class.posted
			then ui.badge({ key = "posted", label = POSTED[class.posted] or "Marked", chip = true,
				tone = if class.posted == "Absent" then "danger" elseif class.posted == "Present" then "success" else "accent" })
			else ui.text({ key = "posted", text = "Not posted", style = "label_medium", tone = "neutral" }))
	end
	if class.lab_fat then table.insert(tags, ui.badge({ key = "lab_fat", label = "Lab FAT", tone = "warning", icon = "flask-conical", chip = true })) end
	if insights and class.last and not class.off then table.insert(tags, ui.badge({ key = "last", label = "Last class", tone = "accent", chip = true })) end
	if insights and class.clash then table.insert(tags, ui.badge({ key = "clash", label = "Clash", tone = "danger", icon = "triangle-alert", chip = true })) end
	-- On a class day, a lab that doesn't meet says so; a day off says it once, in its card.
	if class.off and not view.day_off and class.slot.kind == "lab" then
		table.insert(tags, ui.badge({ key = "no_lab", label = "No lab", tone = "warning", chip = true }))
	end
	return ui.timeline_row({
		key = class.key, block = block_of(class), phase = phase, minute = if view.is_today then minute else nil,
		first = not before or (not view.day_off and class.slot.start - before.slot["end"] >= MIN_BREAK),
		last = not after or (not view.day_off and after.slot.start - class.slot["end"] >= MIN_BREAK),
		muted = class.off or (phase == "done" and not shown),
		quiet = shown,
	}, { #tags > 0 and ui.row({ gap = "sm", wrap = true, align = "center" }, tags) })
end

local function gap_row(from: number, to: number, is_now: boolean, minute: number, done: boolean): UiNode
	return ui.timeline_gap({
		key = `gap.{from}.{to}`, icon = "coffee", active = is_now, done = done,
		label = `Free until {clock(to)}`,
		hint = if is_now then `{compact_minutes(math.max(1, to - minute))} left` else compact_minutes(to - from),
	})
end

--- One page of the pager, and the nodes left over after it.
local function day_page(
	view: Day,
	is_selected: boolean,
	ctx: ScreenCtx,
	monday0: number,
	all: { ClassSlot },
	today: number,
	minute: number,
	cal_map: { [number]: CalDay },
	exam_map: { [number]: { DayPaper } },
	upcoming_exam: UpcomingExam?,
	all_att: { AttCourse },
	att_map: { [string]: AttCourse },
	insights: boolean,
	show_skip: boolean,
	room: number
): (UiNode, number)
	local count = #view.classes
	local meeting_count = #view.meeting_slots
	local lead = view.current or view.next

	local countdown: string? = nil
	if insights and meeting_count == 0 then
		-- The core's count when it has the day, else the calendar's.
		local info = ctx.analytics[`day.{view.day}`]
		local left_days = if info then info.class_days_left else remaining_class_days(cal_map, view.day)
		local exam: UpcomingExam? = if info then info.upcoming_exam
			elseif upcoming_exam and upcoming_exam.day > view.day then upcoming_exam
			else nil
		local parts: { string } = {}
		if left_days > 0 then
			table.insert(parts, `{left_days} class {if left_days == 1 then "day" else "days"} left`)
		end
		if exam then
			table.insert(parts, `{exam.name} starts {day_short_date(exam.day)}`)
		end
		if #parts > 0 then
			countdown = table.concat(parts, " · ")
		end
	end

	local hero: UiNode
	if view.done then
		hero = day_summary(view, insights)
	elseif lead then
		hero = focus(view, lead, today, minute, att_map, insights, show_skip)
	else
		hero = free_day_card(view, countdown)
	end

	local rows: Children = { heading(view, ctx), hero }
	-- The list keeps a native screen's room: items sit flush, each keeping its own.
	local list = { key = tostring(view.day), gap = "none" :: Gap, pad = { x = 8, top = 0, bottom = 16 } }
	if count == 0 then
		-- Only the day on screen lists the week ahead, so the node budget stays tight.
		if is_selected then
			table.insert(rows, week_ahead(view.day, monday0, all, today, minute, cal_map, exam_map, ctx))
			if insights then
				table.insert(rows, attendance_watch(all_att, show_skip))
			end
		end
		table.insert(rows, ui.updated_line({ key = "updated", pad = { top = 8 } }))
		return ui.lazy_list(list, rows), room
	end

	table.insert(rows, section_title(
		"classes",
		if view.is_today then "Classes" else "Schedule",
		if meeting_count == 0 then (if view.is_today then "None meet today" else "None meet")
			elseif view.is_today and view.left > 0 and view.left < meeting_count then `{view.left} of {meeting_count} left`
			else `{meeting_count} {if meeting_count == 1 then "class" else "classes"}`
	))

	local ended: number? = nil
	for i, class in view.classes do
		local slot = class.slot
		if not view.day_off and ended and slot.start - ended >= MIN_BREAK then
			local gap_now = view.is_today and ended <= minute and slot.start > minute
			table.insert(rows, gap_row(ended, slot.start, gap_now, minute, view.done or (view.is_today and ended <= minute)))
		end
		ended = math.max(ended or 0, slot["end"])
		local att = if insights and not class.lab_fat and not class.off then attendance_for(slot, att_map) else nil
		if room >= CARD_NODES then
			room -= CARD_NODES
			table.insert(rows, class_card(view, i, minute, att, insights, show_skip))
		else
			table.insert(
				rows,
				ui.section_card({
					key = class.key,
					title = name_of(slot),
					subtitle = joined({ span(slot.start, slot["end"]), place_of(slot) }),
					on_press = { name = "open", arg = class.key },
				}, {})
			)
		end
	end
	table.insert(rows, ui.updated_line({ key = "updated", pad = { top = 8 } }))
	return ui.lazy_list(list, rows), room
end

-- Weekly overview mode --------------------------------------------------------------------------

local function weekly_view(days: { Day }): UiNode
	local columns: { TimeColumn } = {}
	for _, view in days do
		if #view.classes == 0 then continue end
		local blocks: { TimeBlock } = {}
		for _, class in view.classes do table.insert(blocks, block_of(class)) end
		local cal = view.cal
		table.insert(columns, {
			label = SHORT_DAYS[time.weekday(view.day)], day = view.day, blocks = blocks,
			note = if cal and cal.mark == "holiday" then "Holiday" elseif cal and cal.mark == "no_classes" then "No class"
				elseif cal and cal.mark == "exam" then cal.title else nil,
		})
	end
	return ui.time_grid({ key = "weekly", columns = columns, grow = true })
end

-- The class sheet -------------------------------------------------------------------------------

local function class_sheet(
	class: Class,
	ctx: ScreenCtx,
	att: AttCourse?,
	faculty_match: FacultyEntry?,
	show_skip: boolean
): UiNode
	local slot = class.slot
	local credits = if type(slot.credits) == "number" then slot.credits else nil
	local where = place_of(slot)

	local faculty_row: UiNode | false = false
	if slot.faculty ~= "" then
		faculty_row = ui.info_row({
			key = "faculty", icon = "user", label = "Faculty", text = slot.faculty,
			on_press = if faculty_match then { name = "faculty", arg = faculty_match.emp_id } else nil,
		})
	end

	local att_block: UiNode | false = false
	if ctx.insights then
		if class.lab_fat then
			att_block = ui.panel({ key = "att_note", gap = "sm", corner = "large", raised = true }, {
				ui.text({ text = "Lab FAT: this session doesn't count towards attendance.", style = "body_medium", tone = "neutral", nums = false }),
			})
		elseif att then
			local tone = att_tone(att)
			att_block = ui.panel({
				key = "att_card", tone = tone, gap = "sm", corner = "extra_large", on_press = { name = "att_detail", arg = att.key },
			}, {
				ui.row({ gap = "lg", align = "center" }, {
					ui.ring_label({ centered = true, value = math.clamp(att.percent / 100, 0, 1),
						label = tostring(math.round(att.percent)), tone = tone }),
					ui.row({ gap = "sm", align = "center", grow = true }, {
						ui.column({ gap = "none", grow = true }, {
							ui.text({ text = if show_skip and att.advice ~= "" then att.advice else "Attendance",
								style = "title_small", emphasized = true, nums = false }),
							ui.text({ text = `{att.attended} of {att.total} attended`, style = "body_medium" }),
						}),
						ui.icon({ icon = "chevron-right" }),
					}),
				}),
			})
		else
			att_block = ui.panel({ key = "att_empty", gap = "sm", corner = "large", raised = true }, {
				ui.text({ text = "No attendance for this course yet. It shows here once VTOP counts a class.", style = "body_medium", tone = "neutral", nums = false }),
			})
		end
	end

	local tone = if class.lab_fat then "warning" else tone_of(slot)
	local kind = if class.lab_fat then "Lab FAT" elseif slot.kind == "lab" then "Lab" else "Theory"
	return ui.sheet({ key = "class", half_stop = true, on_dismiss = "close" }, {
		ui.column({ gap = "none" }, {
			ui.row({ gap = "md", align = "start" }, {
				ui.column({ grow = true, gap = "none" }, {
					ui.text({ text = joined({ kind, slot.code }), style = "label_large", tone = tone, deep = true, nums = false }),
					ui.spacer({ size = 6 }),
					ui.text({ text = name_of(slot), style = "headline_small", emphasized = true, nums = false }),
				}),
				ui.medallion({ value = slot.room, caption = slot.block, tone = tone, label = `Room {slot.room}, {slot.block}` }),
			}),
			ui.spacer({ size = 18 }),
			ui.fact_grid({ split_last = credits ~= nil and credits > 0 }, {
				ui.info_row({
					key = "when",
					icon = "clock",
					label = "When",
					text = joined({
						`{WEEKDAYS[slot.day]}, {span(slot.start, slot["end"])}`,
						length(slot["end"] - slot.start),
					}),
				}),
				where ~= "" and ui.info_row({
					key = "where",
					icon = "map-pin",
					label = "Where",
					text = where,
				}),
				faculty_row,
				ui.info_row({
					key = "code",
					icon = "hash",
					label = "Code and slot",
					text = joined({ slot.code, if slot.slot ~= "" then `Slot {slot.slot}` else "" }),
				}),
				if credits and credits > 0
					then ui.info_row({
						key = "credits",
						icon = "award",
						label = "Credits",
						text = `{credits} {if credits == 1 then "credit" else "credits"}`,
					})
					else false,
			}),
			att_block and ui.spacer({ size = 14 }),
			att_block,
		}),
	})
end

-- The screen ------------------------------------------------------------------------------------

--- The week on screen, its sheet, and the native faculty sheet if opened.
local function week(all: { ClassSlot }, state: State, ctx: ScreenCtx): (UiNode, UiNode | false, UiNode | false)
	local today, minute = time.ist_day_and_minute(ctx.now_ms)
	local monday0 = today - time.weekday(today) + 1
	local week_offset = math.clamp(state.week or 0, 0, MAX_WEEK_OFFSET)
	local monday = monday0 + week_offset * 7
	local mode = if state.mode == "week" then "week" else "agenda"

	-- Keep the selected day inside the currently shown week.
	local selected = if week_offset == 0 then today else monday
	if state.day and state.day >= monday and state.day < monday + 7 then
		selected = state.day
	end

	local cal_map = calendar_index(ctx)
	local exam_map, upcoming_exam = exams_index(ctx, today, minute)
	local all_att, att_map = attendance_index(ctx)
	local show_skip = ctx.insights and ctx.settings.show_skip_advice == true

	local cells: { WeekCell } = {}
	local days: { Day } = {}
	local sheet: UiNode | false = false
	local total = 0
	for i = 1, 7 do
		local view = day_of(all, monday + i - 1, today, minute, cal_map, exam_map)
		for _, class in view.classes do
			local extra = ctx.analytics[`{view.day}.{class.slot.start}.{class.slot.code}`]
			if extra then
				class.last = extra.last
				class.posted = if view.done and type(extra.posted) == "string" then extra.posted else nil
				class.lab_fat = extra.state == "LabFat"
			end
		end
		days[i] = view
		cells[i] = {
			day = view.day,
			count = #view.meeting_slots,
			marked = #view.papers > 0,
		}
		total += #view.classes
		if not sheet and state.open then
			for _, class in view.classes do
				if class.key == state.open then
					local att = if ctx.insights and not class.lab_fat then attendance_for(class.slot, att_map) else nil
					local fac = match_faculty(ctx, class.slot.faculty)
					sheet = class_sheet(class, ctx, att, fac, show_skip)
					break
				end
			end
		end
	end

	local faculty_slot: UiNode | false = if state.faculty_id
		then ui.native_slot({
			key = "faculty_sheet",
			slot = "faculty_sheet",
			arg = state.faculty_id,
			on_dismiss = "close_faculty",
		})
		else false

	if mode == "week" then
		return weekly_view(days), sheet, faculty_slot
	end

	-- The day on screen takes its room first, then the ones beside it.
	local at = selected - monday + 1
	local pages: Children = table.create(7, false)
	local budget = MAX_NODES - FRAME_NODES - 7 * DAY_NODES - LINE_NODES * total
	local page, room = day_page(
		days[at],
		true,
		ctx,
		monday0,
		all,
		today,
		minute,
		cal_map,
		exam_map,
		upcoming_exam,
		all_att,
		att_map,
		ctx.insights,
		show_skip,
		budget
	)
	pages[at] = page
	for i, view in days do
		if i ~= at then
			pages[i], room = day_page(
				view,
				false,
				ctx,
				monday0,
				all,
				today,
				minute,
				cal_map,
				exam_map,
				upcoming_exam,
				all_att,
				att_map,
				ctx.insights,
				show_skip,
				room
			)
		end
	end

	return ui.column({ gap = "md", grow = true }, {
		ui.week_strip({
			key = "week", days = cells, selected = selected, pager = "days", on_select = "day",
			on_previous = if week_offset > 0 then "prev_week" else nil,
			on_next = if week_offset < MAX_WEEK_OFFSET then "next_week" else nil,
		}),
		ui.pager({ key = "days", selected = tostring(selected), on_select = "swipe", grow = true }, pages),
	}),
		sheet,
		faculty_slot
end

return screen({
	id = "timetable",
	title = "Timetable",
	icon = "calendar-days",
	group = "academics",
	pages = { "timetable", "attendance", "calendar", "exams", "faculty" },

	init = function(ctx: ScreenCtx): State
		return { semester = ctx.semester, mode = if ctx.settings.weekly then "week" else "agenda", week = 0 }
	end,

	update = function(state: State, event: UiEvent, ctx: ScreenCtx): (State, { Effect }?)
		local nextState = table.clone(settled(state, ctx))
		local today = time.ist_day_and_minute(ctx.now_ms)
		local monday0 = today - time.weekday(today) + 1

		if event.type == "number" then
			nextState.day = event.value
			log.info("day", { day = event.value, by = "tap" })
		elseif event.type == "select" then
			if event.action.name == "mode" then
				nextState.mode = if event.id == "week" then "week" else "agenda"
				log.info("mode", { mode = nextState.mode })
			else
				nextState.day = tonumber(event.id)
				log.info("day", { day = nextState.day, by = "swipe" })
			end
		elseif event.type == "action" then
			local name = event.action.name
			local arg = event.action.arg
			if name == "toggle" then
				local weekly = nextState.mode ~= "week"
				nextState.mode = if weekly then "week" else "agenda"
				return nextState, {
					{ type = "haptic", style = "tick" },
					{ type = "set_setting", key = "weekly", value = { type = "bool", on = weekly } },
				}
			elseif name == "today" then
				nextState.week = 0
				nextState.day = nil
			elseif name == "prev_week" then
				local w = math.max(0, (nextState.week or 0) - 1)
				nextState.week = w
				nextState.day = (nextState.day or today) - 7
			elseif name == "next_week" then
				local w = math.min(MAX_WEEK_OFFSET, (nextState.week or 0) + 1)
				nextState.week = w
				local cur = nextState.day or today
				nextState.day = cur + 7
			elseif name == "jump" and arg then
				local target = tonumber(arg)
				if target and target >= monday0 then
					local w = math.clamp((target - monday0) // 7, 0, MAX_WEEK_OFFSET)
					nextState.week = w
					nextState.day = target
					nextState.mode = "agenda"
				end
			elseif name == "open" then
				nextState.open = arg
			elseif name == "close" then
				nextState.open = nil
			elseif name == "faculty" and arg then
				nextState.open = nil
				nextState.faculty_id = arg
			elseif name == "close_faculty" then
				nextState.faculty_id = nil
			elseif name == "att_detail" and arg then
				nextState.open = nil
				local _, att_map = attendance_index(ctx)
				local course = att_map[arg]
				local title = if course and course.name ~= "" then course.name else arg
				log.info("open_attendance", { course = arg })
				return nextState, { { type = "open_detail", screen = "attendance", item = arg, title = title } }
			end
			log.info(name, { arg = arg })
		end
		return nextState, nil
	end,

	view = function(saved: State, ctx: ScreenCtx): UiNode
		clock24h = ctx.settings.clock_24h == true
		local state = settled(saved, ctx)
		local data = data_of(ctx)
		local body: UiNode | false = false
		local sheet: UiNode | false = false
		local faculty_slot: UiNode | false = false
		if data then
			local all = timetable.slots(data)
			if #all == 0 then
				body = ui.empty_state({
					icon = "calendar-x",
					title = "No timetable yet",
					message = "VTOP has no classes for this semester yet. Once your courses are registered they "
						.. "show up here. Pull down to check again.",
				})
			else
				body, sheet, faculty_slot = week(all, state, ctx)
			end
		end
		local weekly = state.mode == "week"
		return ui.page({ page = "timetable", pull_to_refresh = true, trailing = {
			ui.icon_button({ key = "toggle", icon = if weekly then "list-todo" else "columns-3",
				label = if weekly then "Show agenda" else "Show weekly timetable", style = "plain", large = true, on_press = "toggle" }),
		} }, {
			body,
			sheet,
			faculty_slot,
		})
	end,
})
