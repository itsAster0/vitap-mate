--!strict
-- Marks: a card for each course with its weighted total so far, which opens to its assessments.
-- With Insights off it shows only what VTOP says. Design: `features/marks`.

-- `import` is untyped, so these repeat what this screen reads of `shared/marks`.
type Kind = "all" | "theory" | "lab"
type Assessment = {
	title: string,
	scored: number?,
	max: number,
	weightage: number?,
	weighted: number?,
	reported_weighted: number?,
	percent: number?,
	band: string,
	remark: string?,
	reevaluation: boolean,
}
type Course = {
	key: string,
	code: string,
	name: string,
	kind: "theory" | "lab",
	is_project: boolean,
	faculty: string,
	slot: string,
	assessments: { Assessment },
	weighted: number,
	max_weighted: number,
	percent: number?,
	band: string,
	latest: number?,
}
type Seen = { [string]: number }
type Data = { records: { any }, semester_id: string, update_time: number }
type Marks = {
	TONES: { [string]: Tone },
	courses: (data: Data, seen: Seen) -> { Course },
	note_posted: (data: Data, seen: Seen) -> (Seen, boolean),
	of_kind: (all: { Course }, kind: Kind) -> { Course },
	is_assessed: (assessment: Assessment) -> boolean,
	marks_label: (value: number) -> string,
	percent_label: (value: number) -> string,
	score_label: (assessment: Assessment) -> string,
	to_come: (course: Course) -> number,
}
local marks: Marks = import("shared/marks")
local show = marks.marks_label

type State = { filter: Kind, expanded: { string } }

local TABS: { { id: Kind, label: string, icon: Icon } } = {
	{ id = "all", label = "All", icon = "layout-grid" },
	{ id = "theory", label = "Theory", icon = "book-open" },
	{ id = "lab", label = "Lab", icon = "flask-conical" },
}

-- The engine refuses a tree over 1,500 nodes. At most: the screen without its cards, a folded card,
-- what opening one adds, and each assessment in it.
local MAX_NODES = 1500
local FRAME_NODES = 15
local CARD_NODES = 20
local OPEN_NODES = 9
local ASSESSMENT_NODES = 13

local function data_of(ctx: ScreenCtx): Data?
	local page = ctx.pages.marks
	return if page and page.status == "ready" then page.data else nil
end

--- When each mark was first seen, with the ones on screen now; whether any was new.
local function seen_in(data: Data): (Seen, boolean)
	return marks.note_posted(data, store.get("seen." .. data.semester_id) or {})
end

-- `view` only reads the store, so marks that arrive while the screen is open are saved here, at the
-- next touch or the next time it opens, with the time they were fetched.
local function save_seen(ctx: ScreenCtx)
	local data = data_of(ctx)
	if data then
		local seen, added = seen_in(data)
		if added then
			store.set("seen." .. data.semester_id, seen)
		end
	end
end

-- The card --------------------------------------------------------------------------------------

local function assessment_row(assessment: Assessment, key: string, latest: boolean, insights: boolean): UiNode
	local band, weight = assessment.band, assessment.weightage
	local tone: Tone = if insights or band == "absent" then marks.TONES[band] else "neutral"
	local weighted = if insights then assessment.weighted else assessment.reported_weighted
	local scored = if band == "absent" then nil else assessment.scored

	local lead: UiNode | false = false
	local detail: UiNode | false = false
	if insights then
		-- What it added to the total, or a dot when it does not count.
		lead = if weight
			then ui.badge({ label = if weighted then "+" .. show(weighted) else "–", tone = tone })
			else ui.icon({ icon = "dot", tone = tone })
		if assessment.scored or weight then
			detail = ui.row({ gap = "md", align = "center" }, {
				ui.progress_bar({ value = math.clamp((assessment.percent or 0) / 100, 0, 1), tone = tone, grow = true }),
				if weight
					then ui.text({
						text = `{show(weight)}% → {if weighted then show(weighted) else "–"}`,
						style = "label_medium",
						tone = "neutral",
						align = "end",
					})
					else false,
			})
		end
	elseif weight or weighted then
		local parts: { string } = {}
		if weight then
			table.insert(parts, `Weightage {show(weight)}%`)
		end
		if weighted then
			table.insert(parts, `Weighted {show(weighted)}`)
		end
		detail = ui.text({ text = table.concat(parts, " · "), style = "label_medium", tone = "neutral" })
	end

	local remark = assessment.remark
	return ui.column({ key = key, gap = "xs" }, {
		ui.row({ gap = "sm", align = "center" }, {
			lead,
			ui.text({ text = assessment.title, style = "title_small", max_lines = 2, grow = true }),
			insights and latest and ui.status_chip({ label = "Latest", tone = "accent" }),
			insights and assessment.reevaluation and ui.status_chip({ label = "Re-evaluation", tone = "neutral" }),
			if scored
				then ui.row({ gap = "none" }, {
					ui.text({ text = show(scored), style = "title_small", emphasized = true }),
					ui.text({ text = " / " .. show(assessment.max), style = "title_small", tone = "neutral" }),
				})
				else ui.status_chip({ label = marks.score_label(assessment), tone = tone }),
		}),
		detail,
		if remark then ui.text({ text = remark, style = "label_medium", tone = "neutral" }) else false,
	})
end

local function assessments(course: Course, insights: boolean): UiNode
	local who: { string } = {}
	for _, part in { course.faculty, course.slot } do
		if part ~= "" then
			table.insert(who, part)
		end
	end
	local blocks: Children = {
		ui.row({ key = "faculty", gap = "xs", align = "center" }, {
			ui.icon({ icon = "user", tone = "neutral" }),
			ui.text({
				text = table.concat(who, " · "),
				style = "label_large",
				tone = "neutral",
				max_lines = 1,
				grow = true,
			}),
		}),
	}
	local repeats: { [string]: number } = {}
	for i, assessment in course.assessments do
		-- VTOP may list a title twice.
		local nth = (repeats[assessment.title] or 0) + 1
		repeats[assessment.title] = nth
		table.insert(blocks, assessment_row(assessment, `mark.{nth}.{assessment.title}`, i == course.latest, insights))
	end
	if insights and #course.assessments > 0 then
		table.insert(
			blocks,
			ui.row({ key = "total", align = "center" }, {
				ui.text({ text = "Total", style = "title_small", grow = true }),
				ui.text({
					text = `{show(course.max_weighted)}% → {show(course.weighted)}`,
					style = "title_small",
				}),
			})
		)
	end
	return ui.segmented({}, blocks)
end

--- Each assessed weight of the course, filled as far as it was scored, on a track of 100.
local function weight_bar(course: Course): UiNode
	local spans: { BarSpan } = {}
	local at = 0
	for _, assessment in course.assessments do
		local weight = assessment.weightage
		if weight and not assessment.reevaluation and marks.is_assessed(assessment) then
			table.insert(spans, {
				from = at,
				to = at + weight,
				fill = math.clamp((assessment.weighted or 0) / weight, 0, 1),
				tone = marks.TONES[assessment.band],
			})
			at += weight
		end
	end
	return ui.span_bar({
		spans = spans,
		from = 0,
		to = math.max(100, at),
		label = if course.max_weighted > 0
			then `{show(course.weighted)} of {show(course.max_weighted)}`
			else "No marks yet",
	})
end

local function course_card(course: Course, open: boolean, insights: boolean): UiNode
	local latest = if insights and course.latest then course.assessments[course.latest] else nil
	local percent = course.percent
	local count = #course.assessments
	local to_come = marks.to_come(course)

	local summary = if latest
		then `{latest.title} · {marks.score_label(latest)}`
		elseif insights or count == 0 then "No marks yet"
		else `{count} {if count == 1 then "assessment" else "assessments"}`

	return ui.section_card({ key = course.key, on_press = { name = "toggle", arg = course.key } }, {
		ui.column({ gap = "md" }, {
			ui.row({ gap = "md", align = "start" }, {
				ui.column({ gap = "xs", grow = true }, {
					ui.text({
						text = if course.name ~= "" then course.name else course.code,
						style = "title_medium",
						max_lines = 2,
					}),
					ui.row({ gap = "sm", align = "center" }, {
						ui.kind_chip({ course = if course.is_project then "project" else course.kind }),
						ui.text({ text = course.code, style = "label_medium", tone = "neutral", max_lines = 1 }),
					}),
				}),
				insights and ui.column({ gap = "xs", align = "end" }, {
					ui.row({ gap = "none" }, {
						ui.rolling_text({ text = show(course.weighted), style = "headline_medium", emphasized = true }),
						ui.rolling_text({
							text = " / " .. show(course.max_weighted),
							style = "headline_medium",
							tone = "neutral",
							emphasized = true,
						}),
					}),
					if percent
						then ui.status_chip({ label = marks.percent_label(percent), tone = marks.TONES[course.band] })
						else false,
				}),
			}),
			insights and weight_bar(course),
			ui.row({ gap = "xs", align = "center" }, {
				if latest then ui.icon({ icon = "sparkles", tone = marks.TONES[latest.band] }) else false,
				ui.text({ text = summary, style = "label_large", tone = "neutral", max_lines = 1, grow = true }),
				insights and ui.text({
					text = if to_come > 0 then `{show(to_come)} to come` else "All assessed",
					style = "label_medium",
					tone = "neutral",
					max_lines = 1,
				}),
				ui.icon({ icon = if open then "chevron-up" else "chevron-down", tone = "neutral" }),
			}),
		}),
		ui.reveal({ open = open }, {
			-- The empty column makes the gap above the list, and folds away with it.
			open and ui.column({ gap = "md" }, { ui.column({}, {}), assessments(course, insights) }),
		}),
	})
end

-- The screen ------------------------------------------------------------------------------------

type Tab = { id: Kind, label: string, icon: Icon, courses: { Course } }

--- All alone unless there are both theory and labs to tell apart.
local function tabs_of(courses: { Course }): { Tab }
	local tabs: { Tab } = {}
	for _, tab in TABS do
		local some = marks.of_kind(courses, tab.id)
		if #some == 0 then
			return { tabs[1] }
		end
		table.insert(tabs, { id = tab.id, label = `{tab.label} {#some}`, icon = tab.icon, courses = some })
	end
	return tabs
end

local function list(tab: Tab, state: State, insights: boolean, room: number): (UiNode, number)
	local rows: Children = {}
	for _, course in tab.courses do
		local cost = OPEN_NODES + ASSESSMENT_NODES * #course.assessments
		local open = table.find(state.expanded, course.key) ~= nil and cost <= room
		if open then
			room -= cost
		end
		table.insert(rows, course_card(course, open, insights))
	end
	if not insights then
		table.insert(rows, ui.native_slot({ key = "insights", slot = "insights_hint" }))
	end
	table.insert(rows, ui.updated_line({ key = "updated" }))
	return ui.lazy_list({ key = tab.id, gap = "md" }, rows), room
end

local function course_tabs(courses: { Course }, state: State, insights: boolean): UiNode
	local tabs = tabs_of(courses)
	local shown = 1
	local room = MAX_NODES - FRAME_NODES
	local options: { ChoiceOption } = {}
	for i, tab in tabs do
		if tab.id == state.filter then
			shown = i
		end
		room -= CARD_NODES * #tab.courses
		options[i] = { id = tab.id, label = tab.label, icon = tab.icon }
	end
	-- The list on screen takes its room first; only then do open cards show on the ones beside it.
	local first, left = list(tabs[shown], state, insights, room)
	local lists: Children = {}
	for i, tab in tabs do
		if i == shown then
			lists[i] = first
		else
			lists[i], left = list(tab, state, insights, left)
		end
	end
	local selected = tabs[shown].id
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
	id = "marks",
	title = "Marks",
	icon = "chart-column",
	group = "academics",
	pages = { "marks" },

	init = function(ctx: ScreenCtx): State
		save_seen(ctx)
		return { filter = "all", expanded = {} }
	end,

	update = function(state: State, event: UiEvent, ctx: ScreenCtx): (State, { Effect }?)
		save_seen(ctx)
		if event.type == "select" then
			for _, tab in TABS do
				if tab.id == event.id then
					log.info("filter", { filter = tab.id, by = if event.action.name == "swipe" then "swipe" else "tap" })
					return { filter = tab.id, expanded = state.expanded }, nil
				end
			end
		elseif event.type == "action" and event.action.name == "toggle" and event.action.arg then
			local key = event.action.arg
			local expanded = table.clone(state.expanded)
			local at = table.find(expanded, key)
			if at then
				table.remove(expanded, at)
			else
				table.insert(expanded, key)
			end
			log.info(if at then "collapse" else "expand", { course = key })
			return { filter = state.filter, expanded = expanded }, nil
		end
		return state, nil
	end,

	view = function(state: State, ctx: ScreenCtx): UiNode
		local data = data_of(ctx)
		local body: UiNode | false = false
		if data then
			local seen = seen_in(data)
			local courses = marks.courses(data, seen)
			body = if #courses == 0
				then ui.empty_state({ icon = "clipboard-list", title = "No marks yet" })
				else course_tabs(courses, state, ctx.insights)
		end
		-- The picker stays above the page while it loads or fails, so another semester can be picked.
		return ui.column({ gap = "none" }, {
			ui.native_slot({ slot = "semester_picker" }),
			ui.page({ page = "marks", pull_to_refresh = true, grow = true }, { body }),
		})
	end,
})
