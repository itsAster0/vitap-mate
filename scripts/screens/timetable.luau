--!strict
-- Timetable: this week a day at a time. Each day opens on what is on now or next, then lists its
-- classes with the free time between them; a tap opens a class. Design: `features/timetable`.

-- `import` is untyped, so these repeat what this screen reads of `shared/timetable`.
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
	day_bar: (day: { ClassSlot }, clock: boolean?) -> SpanBarProps?,
}
local timetable: Timetable = import("shared/timetable")

type State = {
	--- The semester the rest is about: another one starts over, on today.
	semester: string?,
	--- The day picked, nil for today.
	day: number?,
	--- The key of the class whose sheet is up.
	open: string?,
}

--- A class with a key no other has, as VTOP may list one twice.
type Class = { key: string, slot: ClassSlot, clash: boolean }
type Phase = "done" | "now" | "next" | "later"

local WEEKDAYS = { "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday" }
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
--- Free time shorter than this is only a walk to the next room.
local MIN_BREAK = 20

-- The engine refuses a tree over 1,500 nodes. At most: the screen without its days but with a sheet
-- up, a day without its classes, a class as one line with the gap before it, and what its card adds.
local MAX_NODES = 1500
local FRAME_NODES = 40
local DAY_NODES = 35
local LINE_NODES = 4
local CARD_NODES = 17

local function data_of(ctx: ScreenCtx): Data?
	local page = ctx.pages.timetable
	return if page and page.status == "ready" then page.data else nil
end

local function settled(state: State, ctx: ScreenCtx): State
	return if state.semester == ctx.semester then state else { semester = ctx.semester }
end

-- Words -----------------------------------------------------------------------------------------

local function clock(minutes: number): string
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

-- The week --------------------------------------------------------------------------------------

local function classes_of(slots: { ClassSlot }): { Class }
	local classes: { Class } = {}
	local repeats: { [string]: number } = {}
	for i, slot in slots do
		local key = `{slot.day}.{slot.start}.{slot.key}`
		local nth = (repeats[key] or 0) + 1
		repeats[key] = nth
		local clash = false
		for j, other in slots do
			clash = clash or (i ~= j and slot.start < other["end"] and other.start < slot["end"])
		end
		table.insert(classes, { key = if nth == 1 then key else `{key}.{nth}`, slot = slot, clash = clash })
	end
	return classes
end

type Day = {
	day: number,
	is_today: boolean,
	slots: { ClassSlot },
	classes: { Class },
	phases: { Phase },
	current: Class?,
	next: Class?,
	--- How many have not ended.
	left: number,
}

local function day_of(all: { ClassSlot }, day: number, today: number, minute: number): Day
	local slots = timetable.weekday_slots(all, time.weekday(day))
	local classes = classes_of(slots)
	local view: Day =
		{ day = day, is_today = day == today, slots = slots, classes = classes, phases = {}, left = 0 }
	for i, class in classes do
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
	return view
end

-- A day -----------------------------------------------------------------------------------------

local function heading(view: Day): UiNode
	local _, month, date = time.civil_date(view.day)
	local weekday = WEEKDAYS[time.weekday(view.day)]
	local bar = timetable.day_bar(view.slots, view.is_today)
	local hours = ""
	if bar then
		hours = span(bar.from, bar.to)
		bar.label = `{#view.classes} {if #view.classes == 1 then "class" else "classes"}, {hours}`
	end
	return ui.column({ key = "heading", gap = "md" }, {
		ui.row({ gap = "sm", align = "center" }, {
			ui.column({ gap = "none", grow = true }, {
				ui.text({
					text = if view.is_today then "Today" else weekday,
					style = "display_small",
					emphasized = true,
					max_lines = 1,
				}),
				ui.text({
					text = joined({
						if view.is_today then `{weekday}, {date} {MONTHS[month]}` else `{date} {MONTHS[month]}`,
						hours,
					}),
					tone = "neutral",
					max_lines = 1,
				}),
			}),
			not view.is_today
				and ui.button({ label = "Today", style = "tonal", small = true, icon = "undo-2", on_press = "today" }),
		}),
		if bar then ui.span_bar(bar) else false,
	})
end

--- What is on now, or comes next that day. Only today's has a clock to count down.
local function focus(view: Day, class: Class, insights: boolean): UiNode
	local slot = class.slot
	local live = view.current == class
	local after = if live then view.next else nil
	return ui.hero({
		key = "focus",
		title = name_of(slot),
		subtitle = joined({ span(slot.start, slot["end"]), slot.faculty }),
		mood = if view.is_today then "live" else "calm",
	}, {
		ui.row({ gap = "sm", align = "center", wrap = true }, {
			ui.status_chip({
				label = if live then "Now" elseif view.is_today then "Up next" else "First class",
				tone = tone_of(slot),
				solid = live,
			}),
			ui.kind_chip({ course = slot.kind }),
			place_of(slot) ~= "" and ui.badge({ label = place_of(slot), tone = tone_of(slot), icon = "map-pin" }),
			insights and class.clash and ui.status_chip({ label = "Clash", tone = "danger", icon = "triangle-alert" }),
		}),
		-- On reaching it the screen draws again, so the next class takes its place.
		view.is_today and ui.countdown({
			key = "countdown",
			at_ms = time.ist_unix_ms(view.day, if live then slot["end"] else slot.start),
			ends = live,
			on_reached = "boundary",
		}),
		if after
			then ui.row({ gap = "sm", align = "center" }, {
				ui.column({ gap = "none", grow = true }, {
					ui.text({ text = "Up next", style = "label_medium" }),
					ui.text({ text = name_of(after.slot), style = "title_small", emphasized = true, max_lines = 1 }),
				}),
				ui.text({ text = joined({ clock(after.slot.start), after.slot.room }), style = "label_large" }),
			})
			else false,
	})
end

--- No class is left that day: done with them, or none at all. `coming` is the first one after today.
local function rest(view: Day, coming: Meeting?): UiNode
	local count = #view.classes
	local title = if count == 0
		then "No classes"
		elseif view.is_today then "Done for today"
		else "Classes done"
	local after = ""
	if view.is_today and coming then
		local weekday = WEEKDAYS[time.weekday(coming.day)]
		after = `Next: {name_of(coming.slot)}, {weekday} {clock(coming.slot.start)}`
	end
	return ui.hero({
		key = "focus",
		title = title,
		subtitle = if after ~= "" then after else nil,
		mood = if count == 0 then "celebrate" else "calm",
	}, {
		ui.status_chip({
			label = if count == 0 then "Free day" else `{count} {if count == 1 then "class" else "classes"}`,
			tone = if count == 0 then "success" else "neutral",
			icon = if count == 0 then "sun-medium" else "circle-check",
		}),
	})
end

local function class_card(class: Class, phase: Phase, insights: boolean): UiNode
	local slot = class.slot
	local done, now = phase == "done", phase == "now"
	local muted: Tone? = if done then "neutral" else nil
	local tone: Tone = if done then "neutral" else tone_of(slot)
	local room = if slot.room ~= "" then slot.room else slot.block
	return ui.section_card({ key = class.key, on_press = { name = "open", arg = class.key } }, {
		ui.row({ gap = "md", align = "start" }, {
			ui.column({ gap = "xs" }, {
				ui.text({ text = clock(slot.start), style = "label_large", tone = muted, emphasized = true }),
				ui.text({ text = clock(slot["end"]), style = "body_small", tone = "neutral" }),
				now and ui.status_chip({ label = "Now", tone = tone, solid = true }),
				phase == "next" and ui.status_chip({ label = "Next", tone = tone }),
				done and ui.icon({ icon = "circle-check", tone = "neutral", label = "Done" }),
			}),
			ui.column({ gap = "xs", grow = true }, {
				ui.text({ text = name_of(slot), style = "title_small", tone = muted, emphasized = true, max_lines = 2 }),
				ui.text({
					text = joined({ slot.code, slot.slot }),
					style = "body_small",
					tone = "neutral",
					max_lines = 1,
				}),
				slot.faculty ~= ""
					and ui.text({ text = slot.faculty, style = "body_small", tone = "neutral", max_lines = 1 }),
				ui.row({ gap = "sm", align = "center", wrap = true }, {
					ui.kind_chip({ course = slot.kind }),
					insights
						and class.clash
						and ui.status_chip({ label = "Clash", tone = "danger", icon = "triangle-alert" }),
				}),
			}),
			room ~= "" and ui.column({ gap = "xs", align = "end" }, {
				ui.badge({ label = room, tone = tone, solid = now }),
				room ~= slot.block
					and slot.block ~= ""
					and ui.text({ text = slot.block, style = "label_small", tone = "neutral", max_lines = 1 }),
			}),
		}),
	})
end

local function gap_row(from: number, to: number): UiNode
	return ui.row({ key = `gap.{from}.{to}`, gap = "sm", align = "center" }, {
		ui.icon({ icon = "coffee", tone = "neutral" }),
		ui.text({ text = `Free until {clock(to)} · {length(to - from)}`, tone = "neutral", max_lines = 1 }),
	})
end

--- One page of the pager, and the nodes left over after it.
local function day_page(view: Day, coming: Meeting?, insights: boolean, room: number): (UiNode, number)
	local count = #view.classes
	local lead = view.current or view.next
	local rows: Children = {
		heading(view),
		if lead then focus(view, lead, insights) else rest(view, coming),
	}
	if count > 0 then
		table.insert(
			rows,
			ui.section_header({
				key = "classes",
				title = if view.is_today then "Classes" else "Schedule",
				trailing = ui.text({
					text = if view.is_today and view.left > 0 and view.left < count
						then `{view.left} of {count} left`
						else `{count} {if count == 1 then "class" else "classes"}`,
					style = "label_large",
					tone = "neutral",
				}),
			})
		)
	end
	local ended: number? = nil
	for i, class in view.classes do
		local slot = class.slot
		if ended and slot.start - ended >= MIN_BREAK then
			table.insert(rows, gap_row(ended, slot.start))
		end
		ended = math.max(ended or 0, slot["end"])
		if room >= CARD_NODES then
			room -= CARD_NODES
			table.insert(rows, class_card(class, view.phases[i], insights))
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
	table.insert(rows, ui.updated_line({ key = "updated" }))
	return ui.lazy_list({ key = tostring(view.day), gap = "md" }, rows), room
end

-- The class sheet -------------------------------------------------------------------------------

local function class_sheet(class: Class): UiNode
	local slot = class.slot
	local credits = slot.credits
	local where = place_of(slot)
	return ui.sheet({ key = "class", title = name_of(slot), half_stop = true, on_dismiss = "close" }, {
		ui.column({ gap = "md" }, {
			ui.row({ gap = "sm", align = "center" }, {
				ui.kind_chip({ course = slot.kind }),
				ui.text({ text = slot.code, style = "label_large", tone = tone_of(slot), grow = true }),
				slot.room ~= "" and ui.badge({ label = slot.room, tone = tone_of(slot), solid = true }),
			}),
			ui.segmented({}, {
				ui.info_row({
					key = "when",
					icon = "clock",
					label = "When",
					text = joined({
						`{WEEKDAYS[slot.day]}, {span(slot.start, slot["end"])}`,
						length(slot["end"] - slot.start),
					}),
				}),
				where ~= "" and ui.info_row({ key = "where", icon = "map-pin", label = "Where", text = where }),
				slot.faculty ~= ""
					and ui.info_row({ key = "faculty", icon = "user", label = "Faculty", text = slot.faculty }),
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
		}),
	})
end

-- The screen ------------------------------------------------------------------------------------

--- The week on screen and its sheet, if one is up.
local function week(all: { ClassSlot }, state: State, ctx: ScreenCtx): (UiNode, UiNode | false)
	local today, minute = time.ist_day_and_minute(ctx.now_ms)
	local monday = today - time.weekday(today) + 1
	-- A day picked in a week that has passed is gone from the strip.
	local selected = today
	if state.day and state.day >= monday and state.day < monday + 7 then
		selected = state.day
	end
	local _, coming = timetable.live_next(all, today, minute)

	local cells: { WeekCell } = {}
	local days: { Day } = {}
	local sheet: UiNode | false = false
	local total = 0
	for i = 1, 7 do
		local view = day_of(all, monday + i - 1, today, minute)
		days[i] = view
		cells[i] = { day = view.day, count = #view.classes }
		total += #view.classes
		for _, class in view.classes do
			if class.key == state.open then
				sheet = class_sheet(class)
			end
		end
	end

	-- The day on screen takes its room first, then the ones beside it.
	local at = selected - monday + 1
	local pages: Children = table.create(7, false)
	local page, room =
		day_page(days[at], coming, ctx.insights, MAX_NODES - FRAME_NODES - 7 * DAY_NODES - LINE_NODES * total)
	pages[at] = page
	for i, view in days do
		if i ~= at then
			pages[i], room = day_page(view, coming, ctx.insights, room)
		end
	end
	return ui.column({ gap = "md", grow = true }, {
		ui.week_strip({ key = "week", days = cells, selected = selected, pager = "days", on_select = "day" }),
		ui.pager({ key = "days", selected = tostring(selected), on_select = "swipe", grow = true }, pages),
	}),
		sheet
end

return screen({
	id = "timetable",
	title = "Timetable",
	icon = "calendar-days",
	group = "academics",
	pages = { "timetable" },

	init = function(ctx: ScreenCtx): State
		return { semester = ctx.semester }
	end,

	update = function(state: State, event: UiEvent, ctx: ScreenCtx): (State, { Effect }?)
		local nextState = table.clone(settled(state, ctx))
		if event.type == "number" then
			nextState.day = event.value
			log.info("day", { day = event.value, by = "tap" })
		elseif event.type == "select" then
			nextState.day = tonumber(event.id)
			log.info("day", { day = nextState.day, by = "swipe" })
		elseif event.type == "action" then
			local name = event.action.name
			if name == "today" then
				nextState.day = nil
			elseif name == "open" then
				nextState.open = event.action.arg
			elseif name == "close" then
				nextState.open = nil
			end
			log.info(name, { class = event.action.arg })
		end
		return nextState, nil
	end,

	view = function(saved: State, ctx: ScreenCtx): UiNode
		local state = settled(saved, ctx)
		local data = data_of(ctx)
		local body: UiNode | false = false
		local sheet: UiNode | false = false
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
				body, sheet = week(all, state, ctx)
			end
		end
		-- The picker stays above the page while it loads or fails, so another semester can be picked.
		return ui.column({ gap = "none" }, {
			ui.native_slot({ slot = "semester_picker" }),
			ui.page({ page = "timetable", pull_to_refresh = true, grow = true }, { body }),
			sheet,
		})
	end,
})
