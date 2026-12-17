--!strict
-- Exams: each exam's papers by day, with the room, the seat and when to report. The next paper stands
-- out and counts down on its last day; written ones fold away. Design: `features/exams`.

-- `import` is untyped, so these repeat what this screen reads of `shared/exams`.
type Paper = {
	key: string,
	code: string,
	name: string,
	kind: "theory" | "lab",
	slot: string,
	day: number?,
	start: number?,
	["end"]: number?,
	reporting: number?,
	session: string?,
	venue: string?,
	seat: string?,
	seat_no: string?,
	target_ms: number?,
	done: boolean,
}
type Group = { name: string, papers: { Paper } }
type Data = { exams: { any }, semester_id: string, update_time: number }
type Exams = {
	groups: (data: Data, today: number, minute: number) -> ({ Group }, number?),
	status: (day: number?, start: number?, today: number, minute: number) -> (string, Tone, boolean),
}
local exams: Exams = import("shared/exams")

type State = {
	--- The semester the rest is about: another one starts over.
	semester: string?,
	--- The exam picked, by name so that a new one keeps the pick; nil for the one with papers to come.
	picked: string?,
	--- Written papers that are open, as "CAT-I/CSE2001.theory".
	expanded: { string },
}

local WEEKDAYS = { "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun" }
local MONTHS = { "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec" }
--- A paper further off than this has its days counted, not its hours.
local COUNTDOWN_MS = 24 * 60 * 60 * 1000

-- The engine refuses a tree over 1,500 nodes. At most: the screen without its papers, an exam without
-- its papers, a folded paper with its day's header and the gap before it, and what opening one adds.
local MAX_NODES = 1500
local FRAME_NODES = 15
local GROUP_NODES = 8
local LINE_NODES = 17
local OPEN_NODES = 20

local function data_of(ctx: ScreenCtx): Data?
	local page = ctx.pages.exams
	return if page and page.status == "ready" then page.data else nil
end

local function settled(state: State, ctx: ScreenCtx): State
	return if state.semester == ctx.semester then state else { semester = ctx.semester, expanded = {} }
end

-- Words -----------------------------------------------------------------------------------------

local function clock(minutes: number): string
	local h = minutes // 60
	return string.format("%d:%02d %s", if h % 12 == 0 then 12 else h % 12, minutes % 60, if h < 12 then "AM" else "PM")
end

local function date_label(day: number): string
	local _, month, date = time.civil_date(day)
	return `{WEEKDAYS[time.weekday(day)]} {date} {MONTHS[month]}`
end

local function plural(count: number, one: string, many: string): string
	return `{count} {if count == 1 then one else many}`
end

local function name_of(paper: Paper): string
	return if paper.name ~= "" then paper.name else paper.code
end

local function code_line(paper: Paper): string
	return if paper.slot ~= "" then `{paper.code} · {paper.slot}` else paper.code
end

--- `key`, or with a number after it when the list has it already: VTOP may list a row twice.
local function unique(seen: { [string]: boolean }, key: string): string
	local own, nth = key, 1
	while seen[own] do
		nth += 1
		own = `{key}.{nth}`
	end
	seen[own] = true
	return own
end

-- The paper -------------------------------------------------------------------------------------

local function when_column(paper: Paper): UiNode
	local start, finish = paper.start, paper["end"]
	return ui.column({ gap = "none", align = "end" }, {
		ui.text({
			text = if start then clock(start) else paper.session or "–",
			style = "title_medium",
			emphasized = true,
		}),
		if finish
			then ui.text({ text = `to {clock(finish)}`, style = "label_medium", tone = "neutral" })
			else false,
	})
end

--- Where to sit and when to be there, two to a row.
local function facts(paper: Paper, next: boolean): UiNode | false
	local tiles: { UiNode } = {}
	local function fact(label: string, value: string?, icon: Icon, tone: Tone?)
		if value then
			table.insert(tiles, ui.stat_tile({ value = value, label = label, icon = icon, tone = tone, grow = true }))
		end
	end
	local stands_out: Tone? = if next then "accent" else nil
	fact("Venue", paper.venue, "map-pin", stands_out)
	fact("Seat no.", paper.seat_no, "hash", stands_out)
	fact("Seat", paper.seat, "layout-grid")
	fact("Report by", if paper.reporting then clock(paper.reporting) else nil, "clock", if next then "warning" else nil)
	if #tiles == 0 then
		return false
	end
	local rows: Children = {}
	for i = 1, #tiles, 2 do
		table.insert(rows, ui.row({ key = `facts.{i}`, gap = "xs" }, { tiles[i], tiles[i + 1] or false }))
	end
	return ui.column({ gap = "xs" }, rows)
end

--- The next paper to write.
local function next_card(paper: Paper, key: string, ctx: ScreenCtx): UiNode
	local at = paper.target_ms
	return ui.hero({ key = key, title = name_of(paper), subtitle = code_line(paper), mood = "live" }, {
		ui.row({ gap = "sm", align = "center" }, {
			ui.status_chip({ label = "Next", tone = "accent", solid = true }),
			ui.kind_chip({ course = paper.kind }),
			ui.column({ gap = "none", align = "end", grow = true }, { when_column(paper) }),
		}),
		-- On reaching it the screen draws again: the paper counts as written from its start.
		if at and at > ctx.now_ms and at - ctx.now_ms <= COUNTDOWN_MS
			then ui.countdown({ key = "countdown", at_ms = at, on_reached = "boundary" })
			else false,
		facts(paper, true),
	})
end

local function paper_card(paper: Paper, key: string): UiNode
	return ui.section_card({ key = key }, {
		ui.column({ gap = "md" }, {
			ui.row({ gap = "md", align = "start" }, {
				ui.column({ gap = "xs", grow = true }, {
					ui.text({ text = name_of(paper), style = "title_medium", max_lines = 2 }),
					ui.row({ gap = "sm", align = "center" }, {
						ui.kind_chip({ course = paper.kind }),
						ui.text({ text = code_line(paper), style = "label_medium", tone = "neutral", max_lines = 1 }),
					}),
				}),
				when_column(paper),
			}),
			facts(paper, false),
		}),
	})
end

--- A written paper, one line until it is tapped.
local function written_card(paper: Paper, key: string, id: string, open: boolean): UiNode
	local day, start = paper.day, paper.start
	local line: { string } = {}
	if day then
		table.insert(line, date_label(day))
	end
	if start then
		table.insert(line, clock(start))
	end
	if paper.venue then
		table.insert(line, paper.venue)
	end
	return ui.section_card({ key = key, on_press = { name = "toggle", arg = id } }, {
		ui.row({ gap = "md", align = "center" }, {
			ui.icon({ icon = "circle-check", tone = "neutral", label = "Done" }),
			ui.column({ gap = "none", grow = true }, {
				ui.text({ text = name_of(paper), tone = "neutral", max_lines = if open then 2 else 1 }),
				ui.text({
					text = table.concat(line, " · "),
					style = "label_medium",
					tone = "neutral",
					max_lines = 1,
				}),
			}),
			ui.icon({ icon = if open then "chevron-up" else "chevron-down", tone = "neutral" }),
		}),
		ui.reveal({ open = open }, {
			-- The empty column makes the gap above, and folds away with it.
			open and ui.column({ gap = "md" }, {
				ui.column({}, {}),
				ui.text({ text = code_line(paper), style = "label_medium", tone = "neutral" }),
				facts(paper, false),
			}),
		}),
	})
end

-- An exam ---------------------------------------------------------------------------------------

type Tab = { id: string, group: Group }

local function day_header(day: number, count: number, today: number): UiNode
	local label, tone = exams.status(day, nil, today, 0)
	return ui.section_header({
		key = `day.{day}`,
		title = date_label(day),
		sticky = true,
		trailing = ui.row({ gap = "sm", align = "center" }, {
			count > 1 and ui.text({ text = `{count} exams`, style = "label_medium", tone = "neutral" }),
			ui.status_chip({ label = label, tone = tone }),
		}),
	})
end

--- Papers VTOP has not dated yet.
local function undated(papers: { Paper }): UiNode
	local rows: Children = {}
	local seen: { [string]: boolean } = {}
	for _, paper in papers do
		table.insert(
			rows,
			ui.group_item({ key = unique(seen, paper.key), title = name_of(paper), value = paper.code })
		)
	end
	return ui.list_group({
		key = "undated",
		title = "Date not announced",
		title_end = plural(#papers, "course", "courses"),
	}, rows)
end

--- One page of the pager, and the nodes left over after it.
local function timeline(tab: Tab, state: State, ctx: ScreenCtx, room: number): (UiNode, number)
	local today = time.ist_day_and_minute(ctx.now_ms)
	local on_day: { [number]: number } = {}
	for _, paper in tab.group.papers do
		if paper.day then
			on_day[paper.day] = (on_day[paper.day] or 0) + 1
		end
	end

	local rows: Children = {}
	local without_date: { Paper } = {}
	local seen: { [string]: boolean } = {}
	local previous: number? = nil
	local next_shown = false
	for _, paper in tab.group.papers do
		local day = paper.day
		if not day then
			table.insert(without_date, paper)
			continue
		end
		if day ~= previous then
			if day >= today then
				if ctx.insights and previous and previous >= today and day - previous > 1 then
					table.insert(
						rows,
						ui.row({ key = `gap.{day}`, gap = "xs", align = "center" }, {
							ui.icon({ icon = "book-open-check", tone = "neutral" }),
							ui.text({
								text = `{plural(day - previous - 1, "day", "days")} to prepare`,
								style = "label_medium",
								tone = "neutral",
							}),
						})
					)
				end
				table.insert(rows, day_header(day, on_day[day], today))
			end
			previous = day
		end

		local own = unique(seen, paper.key)
		local key, id = `paper.{own}`, `{tab.id}/{own}`
		if paper.done then
			local open = table.find(state.expanded, id) ~= nil and room >= OPEN_NODES
			if open then
				room -= OPEN_NODES
			end
			table.insert(rows, written_card(paper, key, id, open))
		elseif room < OPEN_NODES then
			table.insert(rows, ui.section_card({ key = key, title = name_of(paper), subtitle = paper.venue }, {}))
		else
			room -= OPEN_NODES
			local card = if next_shown then paper_card(paper, key) else next_card(paper, key, ctx)
			table.insert(rows, card)
			next_shown = true
		end
	end
	if #without_date > 0 then
		table.insert(rows, undated(without_date))
	end
	table.insert(rows, ui.updated_line({ key = "updated" }))
	return ui.lazy_list({ key = tab.id, gap = "sm" }, rows), room
end

--- How far into the exam the student is.
local function progress(group: Group): UiNode | false
	local dated, written = 0, 0
	for _, paper in group.papers do
		if paper.day then
			dated += 1
			written += if paper.done then 1 else 0
		end
	end
	if dated == 0 then
		return false
	end
	return ui.row({ key = "progress", gap = "md", align = "center" }, {
		ui.text({
			text = `{dated - written} to go · {written} written`,
			style = "label_large",
			tone = "neutral",
			grow = true,
		}),
		ui.pips({ filled = written, total = dated }),
	})
end

-- The screen ------------------------------------------------------------------------------------

local function exam_tabs(groups: { Group }, opens: number, state: State, ctx: ScreenCtx): UiNode
	local tabs: { Tab } = {}
	local options: { ChoiceOption } = {}
	local seen: { [string]: boolean } = {}
	local shown = opens
	local room = MAX_NODES - FRAME_NODES
	for i, group in groups do
		local id = unique(seen, group.name)
		tabs[i] = { id = id, group = group }
		options[i] = { id = id, label = group.name }
		if id == state.picked then
			shown = i
		end
		room -= GROUP_NODES + LINE_NODES * #group.papers
	end

	-- The exam on screen takes its room first, then the ones beside it.
	local lists: Children = table.create(#tabs, false)
	lists[shown], room = timeline(tabs[shown], state, ctx, room)
	for i, tab in tabs do
		if i ~= shown then
			lists[i], room = timeline(tab, state, ctx, room)
		end
	end
	local selected = tabs[shown].id
	return ui.column({ gap = "sm", grow = true }, {
		#tabs > 1
			and ui.connected_choice({ options = options, selected = selected, pager = "exams", on_select = "exam" }),
		ctx.insights and progress(groups[shown]),
		ui.pager({ key = "exams", selected = selected, on_select = "swipe", grow = true }, lists),
	})
end

return screen({
	id = "exams",
	title = "Exams",
	icon = "calendar-clock",
	group = "academics",
	pages = { "exams" },

	init = function(ctx: ScreenCtx): State
		return { semester = ctx.semester, expanded = {} }
	end,

	update = function(state: State, event: UiEvent, ctx: ScreenCtx): (State, { Effect }?)
		local nextState = table.clone(settled(state, ctx))
		if event.type == "select" then
			nextState.picked = event.id
			log.info("exam", { exam = event.id, by = if event.action.name == "swipe" then "swipe" else "tap" })
		elseif event.type == "action" and event.action.name == "toggle" and event.action.arg then
			local id = event.action.arg
			local expanded = table.clone(nextState.expanded)
			local at = table.find(expanded, id)
			if at then
				table.remove(expanded, at)
			else
				table.insert(expanded, id)
			end
			nextState.expanded = expanded
			log.info(if at then "collapse" else "expand", { paper = id })
		end
		return nextState, nil
	end,

	view = function(saved: State, ctx: ScreenCtx): UiNode
		local data = data_of(ctx)
		local body: UiNode | false = false
		if data then
			local groups, opens = exams.groups(data, time.ist_day_and_minute(ctx.now_ms))
			body = if opens
				then exam_tabs(groups, opens, settled(saved, ctx), ctx)
				else ui.empty_state({ icon = "calendar-x", title = "No exam schedule yet" })
		end
		-- The picker stays above the page while it loads or fails, so another semester can be picked.
		return ui.column({ gap = "none" }, {
			ui.native_slot({ slot = "semester_picker" }),
			ui.page({ page = "exams", pull_to_refresh = true, grow = true }, { body }),
		})
	end,
})
