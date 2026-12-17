--!strict
-- Attendance: a card for each course against VTOP's 75%. A tap opens the course, where "What if"
-- tries classes to attend or skip. With Insights off it shows only what VTOP says.
-- Design: `features/attendance`.

-- `import` is untyped, so these repeat what this screen reads of `shared/attendance`.
type Filter = "all" | "theory" | "lab" | "low"
type Band = "safe" | "edge" | "low" | "debarred" | "none"
type Course = {
	key: string,
	code: string,
	name: string,
	kind: "theory" | "lab",
	faculty: string,
	attended: number,
	total: number,
	sessions_attended: number,
	sessions_held: number,
	sessions_unposted: number,
	percent: number,
	reported_percent: number?,
	safe: boolean,
	advice: string,
	band: Band,
	debarred: boolean,
	debar_line: string?,
	raw_debar_status: string,
}
type Projection = {
	percent: number,
	safe: boolean,
	attended: number,
	total: number,
	label: string,
	delta_label: string?,
}
type Summary = { attended: number, held: number, percent: number, label: string, low: number, debarred: number }
type Data = { records: { any }, semester_id: string, update_time: number }
type Attendance = {
	THRESHOLD: number,
	TONES: { [Band]: Tone },
	courses: (data: Data) -> { Course },
	project: (course: Course, attend: number, skip: number, od: number) -> Projection,
	summary: (all: { Course }) -> Summary,
	matching: (all: { Course }, filter: Filter) -> { Course },
	percent_label: (percent: number) -> string,
}
local attendance: Attendance = import("shared/attendance")
local LINE = attendance.THRESHOLD / 100

type State = {
	filter: Filter,
	--- The key of the course whose sheet is up.
	open: string?,
	--- Its "what if", in classes or lab sessions.
	attend: number,
	skip: number,
	od: number,
}

local TABS: { { id: Filter, label: string, icon: Icon } } = {
	{ id = "all", label = "All", icon = "layout-grid" },
	{ id = "theory", label = "Theory", icon = "book-open" },
	{ id = "lab", label = "Lab", icon = "flask-conical" },
	{ id = "low", label = "Low", icon = "triangle-alert" },
}

local STANDINGS: { [Band]: string } = {
	safe = "Safe",
	edge = "On the line",
	low = `Below {attendance.THRESHOLD}%`,
	debarred = "Debarred",
	none = "No classes yet",
}

-- The engine refuses a tree over 1,500 nodes. At most: the screen without its cards but with a sheet
-- up, and a card.
local MAX_NODES = 1500
local FRAME_NODES = 60
local CARD_NODES = 18
-- The most one step of "What if" goes to.
local MAX_STEPS = 99

local function data_of(ctx: ScreenCtx): Data?
	local page = ctx.pages.attendance
	return if page and page.status == "ready" then page.data else nil
end

local function share(percent: number): number
	return math.clamp(percent / 100, 0, 1)
end

--- What a course shows. With Insights off only VTOP's own numbers and words, and no verdict on them.
type Shown = {
	name: string,
	tone: Tone,
	percent: string,
	fill: number,
	attended: number,
	held: number,
	unposted: number,
	debar_line: string?,
	--- "Attend 2", or "Can skip 3" for who asked for it in Settings.
	advice: string?,
}

local function shown_of(course: Course, ctx: ScreenCtx): Shown
	local name = if course.name ~= "" then course.name else course.code
	if not ctx.insights then
		local reported, status = course.reported_percent, course.raw_debar_status
		return {
			name = name,
			tone = if course.debarred then "danger" elseif course.total == 0 then "neutral" else "accent",
			percent = if reported then attendance.percent_label(reported) else "–",
			fill = share(reported or 0),
			attended = course.attended,
			held = course.total,
			unposted = 0,
			debar_line = if status ~= "" then status else nil,
		}
	end
	local skips = ctx.settings.show_skip_advice == true
	return {
		name = name,
		tone = attendance.TONES[course.band],
		percent = if course.total == 0 then "–" else attendance.percent_label(course.percent),
		fill = share(course.percent),
		attended = course.sessions_attended,
		held = course.sessions_held,
		unposted = course.sessions_unposted,
		debar_line = course.debar_line,
		advice = if course.total > 0 and (skips or not course.safe) then course.advice else nil,
	}
end

--- The course against the 75% line. VTOP draws no line, so it goes with Insights.
local function course_bar(shown: Shown, insights: boolean): UiNode
	return ui.progress_bar({
		value = shown.fill,
		tone = shown.tone,
		threshold = if insights then LINE else nil,
		label = `{shown.percent}, {shown.attended} of {shown.held} attended`,
	})
end

local function debar_note(course: Course, shown: Shown): UiNode | false
	local line = shown.debar_line
	return if line
		then ui.callout({ icon = if course.debarred then "ban" else "info", text = line, tone = shown.tone })
		else false
end

-- The card --------------------------------------------------------------------------------------

local function verdict(course: Course, shown: Shown, insights: boolean): UiNode | false
	-- VTOP's line may be that one word already.
	if course.debarred and (insights or course.raw_debar_status:lower() ~= "debarred") then
		return ui.status_chip({ label = "Debarred", tone = "danger", icon = "ban", solid = true })
	end
	local advice = shown.advice
	-- "Don't skip" on a safe course is a nudge, not an alarm.
	return if advice
		then ui.status_chip({ label = advice, tone = if course.band == "edge" then "neutral" else shown.tone })
		else false
end

local function course_card(course: Course, ctx: ScreenCtx): UiNode
	local insights = ctx.insights
	local shown = shown_of(course, ctx)
	local rest = (if insights and course.kind == "lab" then " sessions" else "")
		.. if shown.unposted > 0 then ` · {shown.unposted} not posted` else ""

	return ui.section_card({ key = course.key, on_press = { name = "open", arg = course.key } }, {
		ui.column({ gap = "md" }, {
			ui.row({ gap = "md", align = "center" }, {
				ui.badge({ label = shown.percent, tone = shown.tone, solid = course.debarred }),
				ui.column({ gap = "xs", grow = true }, {
					ui.text({ text = shown.name, style = "title_medium", emphasized = true, max_lines = 2 }),
					ui.row({ gap = "sm", align = "center" }, {
						ui.kind_chip({ course = course.kind }),
						ui.text({ text = course.code, style = "label_medium", tone = "neutral", max_lines = 1 }),
					}),
				}),
			}),
			course_bar(shown, insights),
			ui.row({ gap = "sm", align = "center" }, {
				if course.total == 0
					then ui.text({ text = "No classes yet", tone = "neutral", grow = true })
					else ui.row({ gap = "none", grow = true }, {
						ui.rolling_text({ text = tostring(shown.attended), style = "body_medium", emphasized = true }),
						ui.rolling_text({ text = `/{shown.held}`, style = "body_medium", tone = "neutral" }),
						rest ~= "" and ui.text({ text = rest, tone = "neutral", max_lines = 1 }),
					}),
				verdict(course, shown, insights),
			}),
			debar_note(course, shown),
		}),
	})
end

-- The course sheet ------------------------------------------------------------------------------

local function course_hero(course: Course, shown: Shown, insights: boolean): UiNode
	local who = if course.faculty ~= "" then `{course.code} · {course.faculty}` else course.code
	local stats: Children = { ui.stat_tile({ value = tostring(shown.attended), label = "Attended", grow = true }) }
	if insights then
		local missed = tostring(shown.held - shown.attended)
		table.insert(stats, ui.stat_tile({ value = missed, label = "Missed", grow = true }))
	end
	table.insert(
		stats,
		ui.stat_tile({
			value = tostring(shown.held),
			label = if not insights then "Total" elseif course.kind == "lab" then "Sessions" else "Classes",
			grow = true,
		})
	)
	return ui.hero({
		title = shown.percent,
		subtitle = who,
		mood = if course.debarred
			then "urgent"
			elseif insights and (course.band == "low" or course.band == "edge") then "caution"
			else "calm",
	}, {
		ui.row({ gap = "sm", align = "center" }, {
			ui.kind_chip({ course = course.kind }),
			insights and ui.text({ text = STANDINGS[course.band], style = "label_large", grow = true }),
			if shown.advice and not course.debarred
				then ui.text({ text = shown.advice, style = "title_small", emphasized = true, align = "end" })
				else false,
		}),
		course_bar(shown, insights),
		debar_note(course, shown),
		ui.row({ gap = "xs" }, stats),
	})
end

local function what_if(course: Course, state: State): UiNode
	local attended, held = course.sessions_attended, course.sessions_held
	local absences = math.max(0, held - attended)
	-- Fewer may be absent than when it was set, if VTOP posted some since.
	local od = math.min(state.od, absences)
	local changed = state.attend > 0 or state.skip > 0 or od > 0
	local result = attendance.project(course, state.attend, state.skip, od)
	local tone: Tone = if result.safe then "success" else "danger"
	local delta = result.delta_label

	local basis = `Using {attended} of {held} {if course.kind == "lab" then "sessions" else "classes"}`
	if course.sessions_unposted > 0 then
		basis ..= ` · {course.sessions_unposted} not posted`
	end
	return ui.section_card({
		key = "whatif",
		title = "What if",
		subtitle = basis,
		-- Always there, so the card does not jump when it turns on.
		trailing = ui.button({
			label = "Reset",
			style = "ghost",
			small = true,
			disabled = not changed,
			on_press = "reset",
		}),
	}, {
		ui.column({ gap = "md" }, {
			ui.row({ gap = "md", align = "end" }, {
				ui.rolling_text({
					text = result.label .. "%",
					style = "display_medium",
					tone = if changed then tone else nil,
					emphasized = true,
				}),
				if delta then ui.badge({ label = delta, tone = tone, solid = true }) else false,
				changed and ui.text({
					text = `{result.attended} of {result.total}`,
					style = "title_small",
					align = "end",
					grow = true,
				}),
			}),
			ui.progress_bar({
				value = share(result.percent),
				tone = tone,
				threshold = LINE,
				marker = if changed then share(course.percent) else nil,
				label = `{result.label}%, {result.attended} of {result.total}`,
			}),
			ui.stepper({ label = "Attend", value = state.attend, min = 0, max = MAX_STEPS, on_change = "attend" }),
			ui.stepper({ label = "Skip", value = state.skip, min = 0, max = MAX_STEPS, on_change = "skip" }),
			-- On duty but marked absent so far: VTOP turns them present once the OD is in.
			absences > 0 and ui.stepper({
				label = "OD pending",
				value = od,
				min = 0,
				max = absences,
				on_change = "od",
			}),
		}),
	})
end

local function course_sheet(course: Course, state: State, ctx: ScreenCtx): UiNode
	local shown = shown_of(course, ctx)
	return ui.sheet({ key = "course", title = shown.name, on_dismiss = "close" }, {
		ui.column({ gap = "lg" }, {
			course_hero(course, shown, ctx.insights),
			if ctx.insights then what_if(course, state) else ui.native_slot({ slot = "insights_hint" }),
		}),
	})
end

-- The screen ------------------------------------------------------------------------------------

--- Everything held this semester as one figure. VTOP checks each course alone, so it says how many are
--- under the line too.
local function overall(courses: { Course }): UiNode | false
	local sum = attendance.summary(courses)
	if sum.held == 0 then
		return false
	end
	local parts = { `{sum.attended} of {sum.held} classes` }
	if sum.debarred > 0 then
		table.insert(parts, `{sum.debarred} debarred`)
	end
	if sum.low > 0 then
		table.insert(parts, `{sum.low} below {attendance.THRESHOLD}%`)
	end
	local tone: Tone = if sum.percent >= attendance.THRESHOLD then "success" else "danger"
	return ui.hero({
		key = "overall",
		title = `{sum.label}% overall`,
		subtitle = table.concat(parts, " · "),
		mood = if sum.debarred > 0 then "urgent" elseif sum.low > 0 then "caution" else "calm",
	}, {
		ui.progress_bar({ value = share(sum.percent), tone = tone, threshold = LINE, label = `{sum.label}% overall` }),
	})
end

type Tab = { id: Filter, label: string, icon: Icon, courses: { Course } }

--- Theory and Lab only when there are both to tell apart, Low only when Insights finds some. All alone
--- when the lists together would be too many nodes.
local function tabs_of(courses: { Course }, insights: boolean): { Tab }
	local tabs: { Tab } = {}
	local cards = 0
	for _, tab in TABS do
		local some = attendance.matching(courses, tab.id)
		local wanted = #some > 0
		if tab.id == "theory" or tab.id == "lab" then
			wanted = wanted and #some < #courses
		elseif tab.id == "low" then
			wanted = wanted and insights
		end
		if wanted then
			cards += #some
			table.insert(tabs, { id = tab.id, label = `{tab.label} {#some}`, icon = tab.icon, courses = some })
		end
	end
	return if cards * CARD_NODES <= MAX_NODES - FRAME_NODES then tabs else { tabs[1] }
end

local function list(tab: Tab, ctx: ScreenCtx): UiNode
	local rows: Children = {}
	if ctx.insights and tab.id == "all" then
		table.insert(rows, overall(tab.courses))
	end
	for _, course in tab.courses do
		table.insert(rows, course_card(course, ctx))
	end
	if not ctx.insights then
		table.insert(rows, ui.native_slot({ key = "insights", slot = "insights_hint" }))
	end
	table.insert(rows, ui.updated_line({ key = "updated" }))
	return ui.lazy_list({ key = tab.id, gap = "md" }, rows)
end

local function course_tabs(courses: { Course }, state: State, ctx: ScreenCtx): UiNode
	local tabs = tabs_of(courses, ctx.insights)
	local selected: Filter = "all"
	local options: { ChoiceOption } = {}
	local lists: Children = {}
	for i, tab in tabs do
		if tab.id == state.filter then
			selected = tab.id
		end
		options[i] = { id = tab.id, label = tab.label, icon = tab.icon }
		lists[i] = list(tab, ctx)
	end
	return ui.column({ gap = "sm", grow = true }, {
		#tabs > 1 and ui.connected_choice({
			options = options,
			selected = selected,
			label_on_selected = true,
			pager = "courses",
			on_select = "filter",
		}),
		ui.pager({ key = "courses", selected = selected, on_select = "swipe", grow = true }, lists),
	})
end

return screen({
	id = "attendance",
	title = "Attendance",
	icon = "user-check",
	group = "academics",
	pages = { "attendance" },

	init = function(_ctx: ScreenCtx): State
		return { filter = "all", attend = 0, skip = 0, od = 0 }
	end,

	update = function(state: State, event: UiEvent, _ctx: ScreenCtx): (State, { Effect }?)
		local nextState = table.clone(state)
		if event.type == "select" then
			for _, tab in TABS do
				if tab.id == event.id then
					log.info("filter", { filter = tab.id, by = if event.action.name == "swipe" then "swipe" else "tap" })
					nextState.filter = tab.id
				end
			end
		elseif event.type == "number" then
			local name, value = event.action.name, math.clamp(math.round(event.value), 0, MAX_STEPS)
			if name == "attend" then
				nextState.attend = value
			elseif name == "skip" then
				nextState.skip = value
			elseif name == "od" then
				nextState.od = value
			end
			log.info("what if", { [name] = value, course = state.open })
		elseif event.type == "action" then
			-- A course opens with nothing tried yet.
			nextState.attend, nextState.skip, nextState.od = 0, 0, 0
			if event.action.name == "open" then
				nextState.open = event.action.arg
			elseif event.action.name == "close" then
				nextState.open = nil
			end
			log.info(event.action.name, { course = event.action.arg or state.open })
		end
		return nextState, nil
	end,

	view = function(state: State, ctx: ScreenCtx): UiNode
		local data = data_of(ctx)
		local body: UiNode | false = false
		local sheet: UiNode | false = false
		if data then
			local courses = attendance.courses(data)
			body = if #courses == 0
				then ui.empty_state({ icon = "clipboard-list", title = "No attendance yet" })
				else course_tabs(courses, state, ctx)
			for _, course in courses do
				if course.key == state.open then
					sheet = course_sheet(course, state, ctx)
				end
			end
		end
		-- The picker stays above the page while it loads or fails, so another semester can be picked.
		return ui.column({ gap = "none" }, {
			ui.native_slot({ slot = "semester_picker" }),
			ui.page({ page = "attendance", pull_to_refresh = true, grow = true }, { body }),
			sheet,
		})
	end,
})
