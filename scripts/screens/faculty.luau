--!strict
-- Faculty: every faculty member VTOP lists, searched as you type and filtered by school, with a sheet
-- for one person's cabin, email and open hours. Design: `features/faculty`.

type Entry = { emp_id: string, name: string, designation: string, school: string }
type Data = { entries: { Entry }, update_time: number }
type Hours = { day: string, timings: string }
type Detail = {
	emp_id: string,
	name: string,
	designation: string,
	department: string,
	school: string,
	email: string,
	cabin: string,
	intercom: string,
	mobile: string,
	research: string,
	open_hours: { Hours },
	extra: { { label: string, value: string } },
}

type State = {
	query: string,
	--- nil for every school.
	school: string?,
	--- The person whose sheet is open, by employee id.
	open: string?,
	--- The app's own sheet, for what VTOP has not sent here.
	full: string?,
	--- How many rows the list draws.
	limit: number,
}

-- The engine refuses a tree over 1,500 nodes and a list over 512 children. A row is two nodes; rows
-- come in groups of `GROUP_ROWS`, and the list grows by `STEP` at the student's ask.
local FIRST_ROWS = 60
local STEP = 120
local MAX_ROWS = 480
local GROUP_ROWS = 30
local MAX_SCHOOLS = 24
local MAX_TEXT = 300

local NO_VALUE = { [""] = true, ["-"] = true, ["—"] = true, ["NA"] = true, ["N/A"] = true }
local TITLES = { dr = true, prof = true, professor = true, mr = true, mrs = true, ms = true, shri = true, smt = true }
local DAYS = {
	MON = "Monday",
	TUE = "Tuesday",
	WED = "Wednesday",
	THU = "Thursday",
	FRI = "Friday",
	SAT = "Saturday",
	SUN = "Sunday",
}

local function trim(text: string): string
	return (string.match(text, "^%s*(.-)%s*$") or "")
end

local function has_value(value: string?): boolean
	return value ~= nil and NO_VALUE[string.upper(trim(value))] == nil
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

--- VTOP's all-caps names in title case; mixed case stays.
local function nice_case(value: string): string
	local text = trim(value)
	if text ~= string.upper(text) then
		return text
	end
	local words: { string } = {}
	for word in string.gmatch(string.lower(text), "%S+") do
		local at = string.find(word, "%a")
		table.insert(
			words,
			if at then string.sub(word, 1, at - 1) .. string.upper(string.sub(word, at, at)) .. string.sub(word, at + 1) else word
		)
	end
	return table.concat(words, " ")
end

--- The name's words in lower case, titles left out.
local function name_words(name: string): { string }
	local words: { string } = {}
	for word in string.gmatch(string.lower(name), "%a+") do
		if not TITLES[word] then
			table.insert(words, word)
		end
	end
	return words
end

local function initials(name: string): string
	local letters = ""
	for _, word in name_words(name) do
		letters ..= string.upper(string.sub(word, 1, 1))
		if #letters == 2 then
			break
		end
	end
	return letters
end

-- Searching ------------------------------------------------------------------------------------

type Member = { entry: Entry, name: string, designation: string, school: string, words: { string } }

--- How well a word of the search matched, best first.
local NAME_WORD, NAME_START, NAME_PART, OTHER, INITIALS = 0, 1, 2, 3, 4

local function starts_word(text: string, token: string): boolean
	return string.find(" " .. text, "[^%w]" .. token) ~= nil
end

--- The best way `token` is in `member`, or nil when it is not.
local function token_match(member: Member, token: string): number?
	for _, word in member.words do
		if word == token then
			return NAME_WORD
		end
	end
	for _, word in member.words do
		if string.sub(word, 1, #token) == token then
			return NAME_START
		end
	end
	if #token >= 3 then
		for _, word in member.words do
			if string.find(word, token, 1, true) then
				return NAME_PART
			end
		end
	end
	for _, text in { member.school, member.designation } do
		local lower = string.lower(text)
		if (#token > 1 and starts_word(lower, token)) or (#token >= 3 and string.find(lower, token, 1, true)) then
			return OTHER
		end
	end
	-- Codes are looked up by any part of them, letters and digits only.
	if #token >= 2 and string.find(string.lower(member.entry.emp_id), token, 1, true) then
		return OTHER
	end
	-- "pk" for "P Kumar": the first letters of the name's words, in order.
	if #token >= 2 and #token <= 4 then
		local at = 1
		for _, word in member.words do
			if string.sub(word, 1, 1) == string.sub(token, at, at) then
				at += 1
			end
		end
		if at > #token then
			return INITIALS
		end
	end
	return nil
end

--- Members of `school` with every word of `query`, best first and otherwise by name.
local function search(members: { Member }, query: string, school: string?): { Member }
	local tokens: { string } = {}
	for token in string.gmatch(string.lower(query), "[%w]+") do
		-- A title may be left out of a name, so it never filters.
		if not TITLES[token] then
			table.insert(tokens, token)
		end
	end
	type Found = { member: Member, worst: number, sum: number, at: number }
	local found: { Found } = {}
	for at, member in members do
		if school and member.school ~= school then
			continue
		end
		local worst, sum = 0, 0
		for _, token in tokens do
			local quality = token_match(member, token)
			if not quality then
				worst = -1
				break
			end
			worst = math.max(worst, quality)
			sum += quality
		end
		if worst >= 0 then
			table.insert(found, { member = member, worst = worst, sum = sum, at = at })
		end
	end
	table.sort(found, function(a: Found, b: Found): boolean
		if a.worst ~= b.worst then
			return a.worst < b.worst
		elseif a.sum ~= b.sum then
			return a.sum < b.sum
		end
		return a.at < b.at
	end)
	local out: { Member } = {}
	for i, hit in found do
		out[i] = hit.member
	end
	return out
end

local function members_of(data: Data): ({ Member }, { string })
	local members: { Member } = {}
	local seen: { [string]: boolean } = {}
	local schools: { string } = {}
	for _, entry in data.entries do
		-- VTOP has listed one person twice; the list keys rows by id.
		if seen[entry.emp_id] or entry.emp_id == "" then
			continue
		end
		seen[entry.emp_id] = true
		local name = nice_case(entry.name)
		local school = if has_value(entry.school) then trim(entry.school) else ""
		table.insert(members, {
			entry = entry,
			name = name,
			designation = if has_value(entry.designation) then nice_case(entry.designation) else "",
			school = school,
			words = name_words(name),
		})
		if school ~= "" and not table.find(schools, school) then
			table.insert(schools, school)
		end
	end
	table.sort(members, function(a: Member, b: Member): boolean
		local x, y = string.lower(a.name), string.lower(b.name)
		return if x ~= y then x < y else a.entry.emp_id < b.entry.emp_id
	end)
	table.sort(schools)
	return members, schools
end

-- The sheet ------------------------------------------------------------------------------------

local function detail_of(ctx: ScreenCtx, emp_id: string): (Detail?, PageView<any>?)
	local page = ctx.pages.faculty_detail
	if page and page.status == "ready" and (page.data :: Detail).emp_id == emp_id then
		return page.data, page
	end
	return nil, page
end

local function sheet(member: Member, ctx: ScreenCtx): UiNode
	local detail, page = detail_of(ctx, member.entry.emp_id)
	local about = {}
	for _, part in { member.designation, member.school } do
		if part ~= "" then
			table.insert(about, part)
		end
	end
	local rows: Children = {
		ui.row({ key = "who", gap = "md", align = "center" }, {
			ui.badge({ label = initials(member.name), tone = "accent", solid = true }),
			ui.column({ gap = "none", grow = true }, {
				ui.text({ text = clip(member.name), style = "title_large", emphasized = true }),
				#about > 0 and ui.text({ text = clip(table.concat(about, " · ")), style = "body_medium", tone = "neutral" }),
			}),
		}),
	}
	if detail then
		local contacts: Children = {}
		local function contact(key: string, icon: Icon, label: string, value: string, url: string?)
			if has_value(value) then
				local shown = clip(trim(value))
				table.insert(contacts, ui.info_row({
					key = key,
					icon = icon,
					label = label,
					text = shown,
					tone = "accent",
					copy = shown,
					on_press = if url then { name = "open_url", arg = url } else nil,
				}))
			end
		end
		contact("cabin", "map-pin", "Cabin", detail.cabin, nil)
		contact("email", "mail", "Email", detail.email, "mailto:" .. trim(detail.email))
		contact("intercom", "hash", "Intercom", detail.intercom, nil)
		contact("mobile", "phone", "Mobile", detail.mobile, "tel:" .. string.gsub(detail.mobile, "[^%d+]", ""))
		if has_value(detail.department) then
			contact("department", "building-2", "Department", nice_case(detail.department), nil)
		end
		if #contacts > 0 then
			table.insert(rows, ui.list_group({ key = "contact" }, contacts))
		end
		local hours: Children = {}
		for i, hour in detail.open_hours do
			if has_value(hour.day) and has_value(hour.timings) then
				local day = trim(hour.day)
				table.insert(hours, ui.group_item({
					key = `{i}.{day}`,
					title = DAYS[string.upper(string.sub(day, 1, 3))] or nice_case(day),
					value = clip(trim(hour.timings)),
					icon = "clock",
				}))
			end
		end
		if #hours > 0 then
			table.insert(rows, ui.list_group({ key = "hours", title = "Open hours" }, hours))
		end
		if has_value(detail.research) then
			table.insert(rows, ui.list_group({ key = "research", title = "Research" }, {
				ui.text({ text = clip(trim(detail.research)), style = "body_medium" }),
			}))
		end
		local more: Children = {}
		for i, field in detail.extra do
			if has_value(field.value) then
				table.insert(more, ui.group_item({
					key = `{i}.{field.label}`,
					title = clip(nice_case(field.label)),
					value = clip(trim(field.value)),
					copy = true,
				}))
			end
		end
		if #more > 0 then
			table.insert(rows, ui.list_group({ key = "more", title = "More" }, more))
		end
	else
		local failed = page and page.status == "failed"
		table.insert(rows, ui.callout({
			key = "pending",
			icon = if failed then "cloud-off" else "hourglass",
			tone = if failed then "warning" else "neutral",
			text = if failed
				then "Couldn't get this person's cabin and hours from VTOP."
				else "The cabin, email and open hours come from VTOP.",
			below = ui.button({
				label = "Show cabin and hours",
				icon = "contact",
				style = "tonal",
				small = true,
				on_press = { name = "full", arg = member.entry.emp_id },
			}),
		}))
	end
	return ui.sheet({ key = "sheet", title = "Faculty", half_stop = true, on_dismiss = "close" }, rows)
end

-- The list --------------------------------------------------------------------------------------

local function school_chips(schools: { string }, picked: string?): UiNode
	local chips: Children = {
		ui.choice_chip({ key = "all", label = "All", selected = picked == nil, on_press = { name = "school" } }),
	}
	for i, school in schools do
		if i > MAX_SCHOOLS then
			break
		end
		table.insert(chips, ui.choice_chip({
			key = "school:" .. school,
			label = clip(school),
			selected = picked == school,
			on_press = { name = "school", arg = school },
		}))
	end
	return ui.row({ key = "schools", gap = "sm", wrap = true }, chips)
end

local function row(member: Member): UiNode
	local about = {}
	for _, part in { member.designation, member.school } do
		if part ~= "" then
			table.insert(about, part)
		end
	end
	return ui.group_item({
		key = member.entry.emp_id,
		title = clip(member.name),
		supporting = if #about > 0 then clip(table.concat(about, " · ")) else nil,
		lead = ui.badge({ label = initials(member.name), tone = "accent" }),
		chevron = true,
		on_press = { name = "open", arg = member.entry.emp_id },
	})
end

local function list(members: { Member }, schools: { string }, state: State): UiNode
	local school = if state.school and table.find(schools, state.school) then state.school else nil
	local results = search(members, state.query, school)
	local items: Children = {}
	if #schools > 1 then
		table.insert(items, school_chips(schools, school))
	end
	if #results == 0 then
		table.insert(items, ui.empty_state({
			key = "no_results",
			icon = "search",
			title = "No faculty found",
			message = "Try another name, school or employee id.",
			below = ui.button({ label = "Clear filters", style = "tonal", on_press = "clear" }),
		}))
	end
	local shown = math.min(#results, state.limit, MAX_ROWS)
	local group: Children = {}
	local first: string? = nil
	for i = 1, shown do
		local member = results[i]
		first = first or member.entry.emp_id
		table.insert(group, row(member))
		if #group == GROUP_ROWS or i == shown then
			-- Keyed by its first person, so a filter that keeps them keeps their place.
			table.insert(items, ui.list_group({ key = "from." .. (first :: string) }, group))
			group, first = {}, nil
		end
	end
	if shown < #results then
		table.insert(items, ui.row({ key = "more", align = "center" }, {
			if shown < MAX_ROWS
				then ui.button({ label = `Show more · {#results - shown} left`, style = "tonal", on_press = "more" })
				else ui.text({ text = `{#results - shown} more · search to find them`, style = "label_medium", tone = "neutral" }),
		}))
	end
	table.insert(items, ui.updated_line({ key = "updated" }))
	return ui.lazy_list({ key = "list", gap = "sm", grow = true }, items)
end

local function data_of(ctx: ScreenCtx): Data?
	local page = ctx.pages.faculty
	return if page and page.status == "ready" then page.data else nil
end


local function watch(emp_id: string): Effect
	return { type = "watch_page", page = "faculty_detail", args = { { key = "emp_id", value = emp_id } } }
end

local function unwatch(emp_id: string): Effect
	return { type = "unwatch_page", page = "faculty_detail", args = { { key = "emp_id", value = emp_id } } }
end

local function open_url(url: string): Effect
	return { type = "open_url", url = url }
end

return screen({
	id = "faculty",
	title = "Faculty",
	icon = "users",
	group = "campus",
	pages = { "faculty" },

	init = function(_ctx: ScreenCtx): State
		return { query = "", limit = FIRST_ROWS }
	end,

	update = function(state: State, event: UiEvent, _ctx: ScreenCtx): (State, { Effect }?)
		local next = table.clone(state)
		if event.type == "text" and event.action.name == "query" then
			next.query = string.sub(event.value, 1, 120)
			next.limit = FIRST_ROWS
			return next, nil
		elseif event.type ~= "action" then
			return state, nil
		end
		local name, arg = event.action.name, event.action.arg
		local effects: { Effect } = {}
		if name == "school" then
			log.info("school", { school = arg or "all" })
			next.school = if arg == state.school then nil else arg
			next.limit = FIRST_ROWS
		elseif name == "clear" then
			next.query, next.school, next.limit = "", nil, FIRST_ROWS
		elseif name == "more" then
			next.limit = math.min(state.limit + STEP, MAX_ROWS)
		elseif name == "open" and arg then
			log.info("open faculty")
			if state.open and state.open ~= arg then
				table.insert(effects, unwatch(state.open))
			end
			table.insert(effects, watch(arg))
			next.open, next.full = arg, nil
		elseif name == "full" and arg then
			-- The app's sheet fetches what this one is missing.
			table.insert(effects, unwatch(arg))
			next.open, next.full = nil, arg
		elseif name == "close" and state.open then
			table.insert(effects, unwatch(state.open))
			next.open = nil
		elseif name == "close_full" and state.full then
			next.full = nil
		elseif name == "open_url" and arg then
			table.insert(effects, open_url(arg))
		else
			return state, nil
		end
		return next, if #effects > 0 then effects else nil
	end,

	view = function(state: State, ctx: ScreenCtx): UiNode
		local data = data_of(ctx)
		local content: UiNode | false = false
		if data then
			local members, schools = members_of(data)
			if #members == 0 then
				content = ui.empty_state({ icon = "user-x", title = "No faculty listed yet", message = "Pull down to check VTOP again." })
			else
				local open: Member? = nil
				for _, member in members do
					if member.entry.emp_id == state.open then
						open = member
					end
				end
				content = ui.column({ key = "body", gap = "sm", grow = true }, {
						ui.text_field({
							label = "Search",
							value = state.query,
							placeholder = "Search name, school, employee id…",
							input = "search",
							max_chars = 120,
							on_change = "query",
						}),
						list(members, schools, state),
						if open then sheet(open, ctx) else false,
						if state.full
							then ui.native_slot({
								key = "full",
								slot = "faculty_sheet",
								arg = state.full,
								on_dismiss = "close_full",
							})
							else false,
					})
			end
		end
		return ui.page({ page = "faculty", pull_to_refresh = true }, { content })
	end,
})
