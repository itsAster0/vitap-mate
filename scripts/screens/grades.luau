--!strict
-- Grades: the picked semester's grades with its GPA, and beside it every course so far with the CGPA
-- and its trend. With Insights off it shows only what VTOP says. Design: `features/grades`.

-- `import` is untyped, so these repeat what this screen reads of `shared/gpa`.
type GradeCourse = {
	course_id: string,
	course_code: string,
	course_title: string,
	course_type: string,
	grade: string,
	grand_total: string,
}
type Attempt = { course_type: string, grade: string, exam_month: string, result_declared: string }
type Record = {
	course_code: string,
	course_title: string,
	course_type: string,
	course_distribution: string,
	credits: string,
	grade: string,
	exam_month: string,
	attempts: { Attempt },
}
type GradeData = { courses: { GradeCourse }, semester_id: string, update_time: number }
type History = {
	student: { name: string, reg_no: string },
	records: { Record },
	cgpa: { [string]: string },
	update_time: number,
}
type Count = { grade: string, count: number }
type Summary = { gpa: number?, credits: number, credits_earned: number, counts: { Count } }
type Session = { month: string, label: string, courses: { Record }, gpa: number? }
type HistorySummary = {
	cgpa: number?,
	credits_registered: number,
	credits_earned: number,
	counts: { Count },
	mix: { Count },
	sessions: { Session },
	trend: { ChartPoint },
}
type Gpa = {
	parse_credits: (raw: string) -> number?,
	semester_summary: (courses: { GradeCourse }, history: History?) -> Summary,
	history_summary: (history: History) -> HistorySummary,
}
local gpa: Gpa = import("shared/gpa")

type View = "semester" | "history"
type State = {
	view: View,
	--- The grade that History is narrowed to.
	filter: string?,
	--- The keys of History's courses that are open.
	expanded: { string },
}

local VIEWS: { { id: View, label: string, icon: Icon } } = {
	{ id = "semester", label = "Semester", icon = "graduation-cap" },
	{ id = "history", label = "History", icon = "history" },
}

local TONES: { [string]: Tone } = {
	S = "success",
	A = "lab",
	B = "accent",
	C = "warning",
	D = "warning",
	E = "danger",
	F = "danger",
	N = "danger",
}

-- The engine refuses a tree over 1,500 nodes. At most: the screen without its courses, a filter or an
-- exam month, a course of either list, and each part of an open one.
local MAX_NODES = 1500
local FRAME_NODES = 70
local SESSION_NODES = 4
local COURSE_NODES = 7
local PART_NODES = 3

local function ready(ctx: ScreenCtx, name: string): any
	local page = ctx.pages[name]
	return if page and page.status == "ready" then page.data else nil
end

-- Words -----------------------------------------------------------------------------------------

local function trim(s: string): string
	return s:match("^%s*(.-)%s*$") or ""
end

local function letter(grade: string): string
	local own = trim(grade):upper()
	return if own == "" or own == "-" then "–" else own
end

local function tone_of(grade: string): Tone
	return TONES[letter(grade)] or "neutral"
end

local function credits_label(credits: number): string
	return if credits % 1 == 0 then string.format("%d", credits) else string.format("%.1f", credits)
end

local function joined(parts: { string }): string
	local some: { string } = {}
	for _, part in parts do
		if trim(part) ~= "" then
			table.insert(some, trim(part))
		end
	end
	return table.concat(some, " · ")
end

--- `key`, or with a number after it when the list has it already: a course may be taken again.
local function unique(seen: { [string]: boolean }, key: string): string
	local own, nth = key, 1
	while seen[own] do
		nth += 1
		own = `{key}.{nth}`
	end
	seen[own] = true
	return own
end

-- Shared pieces ---------------------------------------------------------------------------------

--- One bar split by how many of each grade there are.
local function grade_mix(counts: { Count }): UiNode | false
	if #counts == 0 then
		return false
	end
	local points: { ChartPoint } = {}
	local said: { string } = {}
	for i, count in counts do
		points[i] = { label = count.grade, value = count.count, tone = tone_of(count.grade) }
		said[i] = `{count.count} {count.grade}`
	end
	return ui.chart({ key = "mix", chart = "stack", points = points, label = table.concat(said, ", ") })
end

--- The large figure at the top of either list.
local function figure(label: string, value: string): UiNode
	return ui.column({ gap = "none" }, {
		ui.text({ text = label, style = "label_medium" }),
		ui.rolling_text({ text = value, style = "display_large", emphasized = true }),
	})
end

type Row = {
	key: string,
	grade: string,
	title: string,
	supporting: string,
	--- The number at the end, and what it is.
	value: string,
	label: string,
}

local function course_row(row: Row, on_press: Action?, below: UiNode?): UiNode
	local mark = letter(row.grade)
	return ui.group_item({
		key = row.key,
		title = row.title,
		supporting = row.supporting,
		lead = ui.badge({ label = mark, tone = tone_of(mark), solid = mark == "S" }),
		trailing = ui.column({ gap = "none", align = "end" }, {
			ui.text({ text = row.value, style = "title_large", emphasized = true, max_lines = 1 }),
			ui.text({ text = row.label, style = "label_small", tone = "neutral" }),
		}),
		below = below,
		on_press = on_press,
	})
end

-- The semester ----------------------------------------------------------------------------------

local function semester_summary(courses: { GradeCourse }, history: History?): UiNode
	local summary = gpa.semester_summary(courses, history)
	local value = summary.gpa
	return ui.hero({ key = "summary", title = "This semester", mood = "live" }, {
		figure("Semester GPA", if value then string.format("%.2f", value) else "–"),
		grade_mix(summary.counts),
		ui.row({ gap = "xs" }, {
			ui.stat_tile({ value = tostring(#courses), label = "Courses", grow = true }),
			-- The page has no credits of its own: they are known once History lists the course.
			if value
				then ui.stat_tile({ value = credits_label(summary.credits), label = "Credits", grow = true })
				else false,
			if value
				then ui.stat_tile({
					value = credits_label(summary.credits_earned),
					label = "Earned",
					tone = if summary.credits_earned < summary.credits then "warning" else "success",
					grow = true,
				})
				else false,
		}),
	})
end

local function semester_list(courses: { GradeCourse }, history: History?, insights: boolean): UiNode
	local rows: Children = {}
	local seen: { [string]: boolean } = {}
	for _, course in courses do
		local total = trim(course.grand_total)
		table.insert(
			rows,
			course_row({
				key = unique(seen, if course.course_id ~= "" then course.course_id else course.course_code),
				grade = course.grade,
				title = if course.course_title ~= "" then course.course_title else course.course_code,
				supporting = joined({ course.course_code, course.course_type }),
				value = if total ~= "" then total else "–",
				label = "total",
			})
		)
	end
	return ui.lazy_list({ gap = "md" }, {
		if insights
			then semester_summary(courses, history)
			else ui.native_slot({ key = "insights", slot = "insights_hint" }),
		ui.list_group({ key = "courses" }, rows),
		ui.updated_line({ key = "updated" }),
	})
end

local function semester_view(ctx: ScreenCtx): UiNode
	local data: GradeData? = ready(ctx, "grades")
	local body: UiNode | false = false
	if data then
		body = if #data.courses == 0
			then ui.empty_state({ icon = "school", title = "No grades for this semester" })
			else semester_list(data.courses, ready(ctx, "grade_history"), ctx.insights)
	end
	-- The picker stays above the page while it loads or fails, so another semester can be picked.
	return ui.column({ key = "semester", gap = "none" }, {
		ui.native_slot({ slot = "semester_picker" }),
		ui.page({ page = "grades", pull_to_refresh = true, grow = true }, { body }),
	})
end

-- The history -----------------------------------------------------------------------------------

local function cgpa_card(history: History, summary: HistorySummary, insights: boolean): UiNode
	-- VTOP's own figures. What it leaves out is worked out from the courses, which goes with Insights.
	local official = history.cgpa
	local value = if insights then summary.cgpa else tonumber(official.cgpa)
	local function credits(worked_out: number, raw: string?): string
		local known = if insights then worked_out else tonumber(raw or "")
		return if known then credits_label(known) else "–"
	end
	local who = joined({ history.student.name, history.student.reg_no })
	return ui.hero({
		key = "cgpa",
		title = "All semesters",
		subtitle = if who ~= "" then who else nil,
		mood = "live",
	}, {
		figure("CGPA", if value then string.format("%.2f", value) else "–"),
		ui.row({ gap = "xs" }, {
			ui.stat_tile({
				value = credits(summary.credits_earned, official.credits_earned),
				label = "Credits earned",
				grow = true,
			}),
			ui.stat_tile({
				value = credits(summary.credits_registered, official.credits_registered),
				label = "Registered",
				grow = true,
			}),
		}),
		grade_mix(summary.mix),
	})
end

--- The GPA of each exam month, once there are two to compare.
local function trend_card(points: { ChartPoint }): UiNode | false
	if #points < 2 then
		return false
	end
	local low, high = 10, 0
	for _, point in points do
		local value: number = point.value
		low = math.min(low, value)
		high = math.max(high, value)
	end
	return ui.section_card({ key = "trend", title = "GPA by semester" }, {
		ui.chart({
			chart = "line",
			points = points,
			min = math.clamp(low - 0.5, 0, 10),
			max = math.clamp(high + 0.3, 0, 10),
		}),
	})
end

local function filters(counts: { Count }, total: number, shown: number, filter: string?): UiNode
	local chips: Children = {
		ui.choice_chip({ key = "all", label = "All", selected = filter == nil, on_press = "filter" }),
	}
	for _, count in counts do
		table.insert(
			chips,
			ui.choice_chip({
				key = `grade.{count.grade}`,
				label = `{count.grade}  {count.count}`,
				selected = filter == count.grade,
				on_press = { name = "filter", arg = count.grade },
			})
		)
	end
	return ui.column({ key = "filters", gap = "sm" }, {
		ui.section_header({
			title = "Courses",
			trailing = ui.text({ text = `{shown} of {total}`, style = "label_large", tone = "neutral" }),
		}),
		ui.row({ gap = "sm", wrap = true }, chips),
	})
end

local PART_LABELS: { [string]: string } = {
	ETH = "Theory component",
	TH = "Theory component",
	ELA = "Lab component",
	LO = "Lab component",
	EPJ = "Project component",
	PJT = "Project component",
}

--- The theory, lab and project parts of an embedded course. An attempt of the course's own type is the
--- same course taken again, not a part.
local function parts_of(record: Record): { Attempt }
	local parts: { Attempt } = {}
	for _, attempt in record.attempts do
		if trim(attempt.course_type) ~= trim(record.course_type) then
			table.insert(parts, attempt)
		end
	end
	return parts
end

local function part_rows(parts: { Attempt }): UiNode
	local rows: Children = {}
	for i, part in parts do
		local kind, declared = trim(part.course_type), trim(part.result_declared)
		table.insert(
			rows,
			ui.row({ key = `part.{i}`, gap = "sm", align = "center" }, {
				ui.text({ text = PART_LABELS[kind:upper()] or kind, grow = true }),
				declared ~= ""
					and ui.text({ text = `Declared {declared}`, style = "label_medium", tone = "neutral" }),
			})
		)
	end
	return ui.column({ gap = "sm" }, { ui.column({}, {}), ui.column({ gap = "sm" }, rows) })
end

local function history_list(history: History, state: State, insights: boolean, room: number): UiNode
	local summary = gpa.history_summary(history)
	-- A grade the list no longer has narrows it to nothing: show all.
	local filter: string? = nil
	for _, count in summary.counts do
		if count.grade == state.filter then
			filter = count.grade
		end
	end

	local sections: { UiNode } = {}
	local shown = 0
	local seen: { [string]: boolean } = {}
	for _, session in summary.sessions do
		local rows: Children = {}
		for _, record in session.courses do
			-- Keyed before the filter, so a course keeps its key under any.
			local key = unique(seen, trim(record.course_code))
			if filter and letter(record.grade) ~= filter then
				continue
			end
			shown += 1
			local parts = parts_of(record)
			local cost = PART_NODES * (#parts + 1)
			local open = table.find(state.expanded, key) ~= nil and #parts > 0 and cost <= room
			if open then
				room -= cost
			end
			local credit = gpa.parse_credits(record.credits)
			table.insert(
				rows,
				course_row({
					key = key,
					grade = record.grade,
					title = if record.course_title ~= "" then record.course_title else record.course_code,
					supporting = joined({ record.course_code, record.course_distribution }),
					value = if credit then credits_label(credit) else "–",
					label = if credit == 1 then "credit" else "credits",
				}, if #parts > 0 then { name = "toggle", arg = key } else nil, if open then part_rows(parts) else nil)
			)
		end
		if #rows > 0 then
			local value = session.gpa
			table.insert(
				sections,
				ui.column({ key = `session.{session.month}`, gap = "xs" }, {
					ui.section_header({
						title = session.label,
						trailing = if insights and value
							then ui.badge({ label = `GPA {string.format("%.2f", value)}` })
							else nil,
					}),
					ui.list_group({}, rows),
				})
			)
		end
	end

	local rows: Children = { cgpa_card(history, summary, insights) }
	table.insert(
		rows,
		if insights then trend_card(summary.trend) else ui.native_slot({ key = "insights", slot = "insights_hint" })
	)
	if #history.records == 0 then
		table.insert(rows, ui.empty_state({ key = "none", icon = "file-x", title = "No courses yet" }))
	else
		table.insert(rows, filters(summary.counts, #history.records, shown, filter))
	end
	for _, section in sections do
		table.insert(rows, section)
	end
	table.insert(rows, ui.updated_line({ key = "updated" }))
	return ui.lazy_list({ gap = "md" }, rows)
end

local function history_view(state: State, ctx: ScreenCtx): UiNode
	local history: History? = ready(ctx, "grade_history")
	local body: UiNode | false = false
	if history then
		local grades: GradeData? = ready(ctx, "grades")
		local courses = #history.records
		if grades then
			courses += #grades.courses
		end
		local room = MAX_NODES - FRAME_NODES - (COURSE_NODES + SESSION_NODES) * courses
		body = history_list(history, state, ctx.insights, room)
	end
	return ui.page({ key = "history", page = "grade_history", pull_to_refresh = true }, { body })
end

-- The screen ------------------------------------------------------------------------------------

return screen({
	id = "grades",
	title = "Grades",
	icon = "graduation-cap",
	group = "academics",
	pages = { "grades", "grade_history" },

	init = function(_ctx: ScreenCtx): State
		return { view = "semester", expanded = {} }
	end,

	update = function(state: State, event: UiEvent, _ctx: ScreenCtx): (State, { Effect }?)
		local nextState = table.clone(state)
		if event.type == "select" then
			for _, view in VIEWS do
				if view.id == event.id then
					log.info("view", { view = view.id, by = if event.action.name == "swipe" then "swipe" else "tap" })
					nextState.view = view.id
				end
			end
		elseif event.type == "action" then
			local name, arg = event.action.name, event.action.arg
			if name == "filter" then
				-- A tap on the grade that is picked takes it off.
				nextState.filter = if arg ~= state.filter then arg else nil
				log.info("filter", { filter = nextState.filter or "all" })
			elseif name == "toggle" and arg then
				local expanded = table.clone(state.expanded)
				local at = table.find(expanded, arg)
				if at then
					table.remove(expanded, at)
				else
					table.insert(expanded, arg)
				end
				nextState.expanded = expanded
				log.info(if at then "collapse" else "expand", { course = arg })
			end
		end
		return nextState, nil
	end,

	view = function(state: State, ctx: ScreenCtx): UiNode
		local options: { ChoiceOption } = {}
		for i, view in VIEWS do
			options[i] = { id = view.id, label = view.label, icon = view.icon }
		end
		-- Each view follows its own page, so one that fails leaves the other to read.
		return ui.column({ gap = "sm" }, {
			ui.connected_choice({ options = options, selected = state.view, pager = "views", on_select = "view" }),
			ui.pager({ key = "views", selected = state.view, on_select = "swipe", grow = true }, {
				semester_view(ctx),
				history_view(state, ctx),
			}),
		})
	end,
})
