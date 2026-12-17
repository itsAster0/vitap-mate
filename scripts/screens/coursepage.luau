--!strict
-- Course page: each registered course with its theory and lab parts. A part opens to the sections
-- VTOP runs for it; a section opens to its lecture plan, the syllabus and the materials, each saved to
-- the download folder with a tap. Design: `features/coursepage`.

type Course = { id: string, code: string, title: string, course_type: string }
type Courses = { courses: { Course }, semester_id: string, update_time: number }
type Class = {
	class_id: string,
	erp_id: string,
	course_code: string,
	course_title: string,
	course_type: string,
	slot: string,
	faculty: string,
	faculty_school: string,
}
type Classes = { classes: { Class }, course_id: string, semester_id: string }
type Material = { label: string, path: string }
type Lecture = { serial: string, date: string, day: string, topic: string, materials: { Material } }
type Detail = {
	class: Class,
	semester_id: string,
	all_materials_path: string,
	general_materials_path: string,
	syllabus_path: string,
	has_course_plan: boolean,
	lectures: { Lecture },
	update_time: number,
}

type Filter = "all" | "material"
type State = {
	--- The semester the rest is about: another one starts over.
	semester: string?,
	--- The part whose sections are open, by VTOP's course id.
	part: string?,
	--- The section whose plan is open.
	class_id: string?,
	erp_id: string?,
	filter: Filter,
	show_all: boolean,
	--- Downloads under way, by effect id.
	busy: { string },
}

-- The engine refuses a tree over 1,500 nodes and a list over 512 children. At most: a course card,
-- a section, a lecture with its materials, and the lectures one plan draws.
local MAX_SECTIONS = 60
local MAX_LECTURES = 150
local MAX_MATERIALS = 6
local UPCOMING_SHOWN = 3
local MAX_TEXT = 400

local WEEKDAYS = { "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun" }
local MONTHS = { "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec" }

local PARTS: { [string]: { label: string, lab: boolean, order: number } } = {
	TH = { label = "Theory", lab = false, order = 1 },
	ETH = { label = "Theory", lab = false, order = 1 },
	LO = { label = "Lab", lab = true, order = 2 },
	ELA = { label = "Lab", lab = true, order = 2 },
	EPJ = { label = "Project", lab = false, order = 3 },
	PJT = { label = "Project", lab = false, order = 3 },
	SS = { label = "Soft skills", lab = false, order = 4 },
}

local function trim(text: string): string
	return (string.match(text, "^%s*(.-)%s*$") or "")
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

local function nice_case(value: string): string
	local text = trim(value)
	if text ~= string.upper(text) then
		return text
	end
	local words: { string } = {}
	for word in string.gmatch(string.lower(text), "%S+") do
		table.insert(words, string.upper(string.sub(word, 1, 1)) .. string.sub(word, 2))
	end
	return table.concat(words, " ")
end

local function short_date(day: number): string
	local _, month, date = time.civil_date(day)
	return `{WEEKDAYS[time.weekday(day)]} {date} {MONTHS[month]}`
end

--- "Reference Material II" is "Material II".
local function material_label(label: string): string
	local text = trim(string.gsub(label, "^[Rr]eference%s+", ""))
	return if text == "" then "Material" else clip(text)
end

-- Courses ---------------------------------------------------------------------------------------

type Part = { id: string, label: string, lab: boolean, order: number }
type Group = { code: string, title: string, parts: { Part } }

--- One card for each code, with its parts in a fixed order.
local function groups_of(data: Courses): { Group }
	local groups: { Group } = {}
	local by_code: { [string]: Group } = {}
	for _, course in data.courses do
		local code = if trim(course.code) ~= "" then trim(course.code) else trim(course.title)
		local group = by_code[code]
		if not group then
			group = { code = code, title = trim(course.title), parts = {} }
			by_code[code] = group
			table.insert(groups, group :: Group)
		end
		local kind = string.upper(trim(course.course_type))
		local known = PARTS[kind]
		table.insert((group :: Group).parts, {
			id = course.id,
			label = if known then known.label elseif kind ~= "" then kind else "Course",
			lab = known ~= nil and known.lab,
			order = if known then known.order else 9,
		})
	end
	for _, group in groups do
		table.sort(group.parts, function(a: Part, b: Part): boolean
			return a.order < b.order
		end)
	end
	return groups
end

local function classes_of(ctx: ScreenCtx, part: string): (Classes?, PageView<any>?)
	local page = ctx.pages.course_page_classes
	if page and page.status == "ready" and (page.data :: Classes).course_id == part then
		return page.data, page
	end
	return nil, page
end

local function detail_of(ctx: ScreenCtx, class_id: string): (Detail?, PageView<any>?)
	local page = ctx.pages.course_page_detail
	if page and page.status == "ready" and (page.data :: Detail).class.class_id == class_id then
		return page.data, page
	end
	return nil, page
end

--- Waiting for a page the screen asked for, or why it did not come.
local function pending(key: string, view: PageView<any>?, what: string, retry: Action): UiNode
	local failed = view and view.status == "failed"
	return ui.callout({
		key = key,
		icon = if failed then "cloud-off" else "hourglass",
		tone = if failed then "warning" else "neutral",
		text = if failed then clip((view :: any).message) else `Getting the {what} from VTOP…`,
		below = ui.button({ label = "Try again", icon = "refresh-cw", style = "ghost", small = true, on_press = retry }),
	})
end

local function sections(ctx: ScreenCtx, part: string, state: State): UiNode
	local data, view = classes_of(ctx, part)
	if not data then
		return pending("sections", view, "sections", { name = "retry_sections", arg = part })
	end
	if #data.classes == 0 then
		return ui.callout({ key = "sections", icon = "book-x", text = "No sections listed", tone = "neutral" })
	end
	local rows: Children = {}
	for i, class in data.classes do
		if i > MAX_SECTIONS then
			break
		end
		local about = {}
		for _, bit in { trim(class.slot), trim(class.faculty_school) } do
			if bit ~= "" then
				table.insert(about, bit)
			end
		end
		table.insert(rows, ui.group_item({
			key = class.class_id,
			title = clip(if trim(class.faculty) ~= "" then nice_case(class.faculty) else "Faculty not listed"),
			supporting = if #about > 0 then table.concat(about, " · ") else nil,
			icon = "user",
			chevron = true,
			on = state.class_id == class.class_id,
			on_press = { name = "section", arg = `{class.class_id}|{class.erp_id}` },
		}))
	end
	return ui.list_group({ key = "sections", title = "Sections", title_end = tostring(#data.classes) }, rows)
end

local function course_card(group: Group, ctx: ScreenCtx, state: State): UiNode
	local chips: Children = {}
	local open: Part? = nil
	for _, part in group.parts do
		local picked = part.id == state.part
		open = if picked then part else open
		table.insert(chips, ui.choice_chip({
			key = part.id,
			label = part.label,
			icon = if part.lab then "flask-conical" else "book-open",
			selected = picked,
			on_press = { name = "part", arg = part.id },
		}))
	end
	return ui.section_card({ key = group.code, title = clip(group.title), subtitle = group.code }, {
		ui.row({ gap = "sm", wrap = true }, chips),
		ui.reveal({ open = open ~= nil }, {
			if open then sections(ctx, open.id, state) else false,
		}),
	})
end

-- One section's plan ------------------------------------------------------------------------------

local function file_button(key: string, label: string, icon: Icon, busy: boolean): UiNode
	return ui.button({
		key = key,
		label = label,
		icon = icon,
		style = "tonal",
		small = true,
		phase = if busy then "busy" else "idle",
		busy_label = "Saving…",
		on_press = { name = "file", arg = key },
	})
end

local function lecture_row(lecture: Lecture, key: string, badge: string?, state: State): UiNode
	local day = time.parse_iso(lecture.date)
	local when = if day then short_date(day) else trim(lecture.day)
	local files: Children = {}
	for i, material in lecture.materials do
		if i > MAX_MATERIALS then
			break
		end
		local id = "material:" .. material.path
		table.insert(files, ui.button({
			key = `{i}.{material.path}`,
			label = material_label(material.label),
			icon = "paperclip",
			style = if badge then "primary" else "tonal",
			small = true,
			phase = if table.find(state.busy, id) then "busy" else "idle",
			busy_label = "Saving…",
			on_press = { name = "material", arg = material.path },
		}))
	end
	local serial = trim(lecture.serial)
	return ui.group_item({
		key = key,
		title = clip(if trim(lecture.topic) ~= "" then trim(lecture.topic) else "No topic given"),
		supporting = if serial ~= "" then `#{serial} · {when}` else when,
		icon = if #lecture.materials > 0 then "paperclip" else "calendar",
		tone = if badge then "accent" else nil,
		highlight = badge ~= nil,
		trailing = if badge then ui.badge({ label = badge, tone = "accent", solid = true }) else nil,
		below = if #files > 0 then ui.row({ gap = "xs", wrap = true }, files) else nil,
	})
end

local function plan(detail: Detail, ctx: ScreenCtx, state: State): UiNode
	local class = detail.class
	local items: Children = {}
	local about = {}
	for _, bit in { trim(class.slot), nice_case(class.faculty) } do
		if bit ~= "" then
			table.insert(about, bit)
		end
	end
	table.insert(items, ui.column({ key = "header", gap = "xs" }, {
		ui.text({ text = clip(trim(class.course_title)), style = "title_large", emphasized = true }),
		ui.row({ gap = "sm", align = "center", wrap = true }, {
			ui.kind_chip({
				course = if string.find(string.lower(class.course_type), "lab") then "lab"
					elseif string.find(string.lower(class.course_type), "project") then "project"
					else "theory",
			}),
			ui.text({ text = clip(trim(class.course_code)), style = "label_medium", tone = "neutral" }),
		}),
		#about > 0 and ui.text({ text = clip(table.concat(about, " · ")), style = "body_medium", tone = "neutral" }),
	}))

	local files: Children = {}
	local function file(key: string, shown: boolean, label: string, icon: Icon)
		if shown then
			table.insert(files, file_button(key, label, icon, table.find(state.busy, "file:" .. key) ~= nil))
		end
	end
	file("syllabus", detail.syllabus_path ~= "", "Syllabus", "file-text")
	file("plan", detail.has_course_plan, "Course plan", "sheet")
	file("general", detail.general_materials_path ~= "", "General material", "folder-archive")
	file("all", detail.all_materials_path ~= "", "All material (zip)", "download")
	if #files > 0 then
		table.insert(items, ui.row({ key = "files", gap = "sm", wrap = true }, files))
	end

	local with_material = 0
	for _, lecture in detail.lectures do
		with_material += if #lecture.materials > 0 then 1 else 0
	end
	table.insert(items, ui.connected_choice({
		key = "filter",
		options = {
			{ id = "all", label = `All lectures ({#detail.lectures})` },
			{ id = "material", label = `With material ({with_material})` },
		},
		selected = state.filter,
		on_select = "filter",
	}))

	local lectures: { Lecture } = {}
	for _, lecture in detail.lectures do
		if (state.filter == "all" or #lecture.materials > 0) and #lectures < MAX_LECTURES then
			table.insert(lectures, lecture)
		end
	end
	local repeats: { [string]: number } = {}
	local function key_of(lecture: Lecture): string
		local id = `{lecture.serial}.{lecture.date}`
		local nth = (repeats[id] or 0) + 1
		repeats[id] = nth
		return `lecture.{id}.{nth}`
	end
	if #lectures == 0 then
		table.insert(items, ui.empty_state({ key = "empty", icon = "book-open", title = "Nothing here yet" }))
	elseif not ctx.insights then
		table.insert(items, ui.section_header({ key = "lectures", title = `Lectures · {#lectures}` }))
		for _, lecture in lectures do
			table.insert(items, lecture_row(lecture, key_of(lecture), nil, state))
		end
		table.insert(items, ui.native_slot({ key = "insights", slot = "insights_hint" }))
	else
		local upcoming: { Lecture } = {}
		local covered: { Lecture } = {}
		for _, lecture in lectures do
			local day = time.parse_iso(lecture.date)
			table.insert(if day and day >= ctx.today then upcoming else covered, lecture)
		end
		local held = #detail.lectures - #upcoming
		table.insert(items, ui.column({ key = "progress", gap = "xs" }, {
			ui.text({ text = `{held} of {#detail.lectures} lectures covered`, style = "label_large", tone = "neutral" }),
			ui.progress_bar({ value = if #detail.lectures > 0 then held / #detail.lectures else 0, tone = "accent" }),
		}))
		if #upcoming > 0 then
			table.insert(items, ui.section_header({ key = "upcoming", title = `Coming up · {#upcoming} planned` }))
			for i, lecture in upcoming do
				if i > UPCOMING_SHOWN and not state.show_all then
					break
				end
				local badge = if i == 1 then (if time.parse_iso(lecture.date) == ctx.today then "TODAY" else "NEXT") else nil
				table.insert(items, lecture_row(lecture, key_of(lecture), badge, state))
			end
			if #upcoming > UPCOMING_SHOWN then
				table.insert(items, ui.button({
					key = "show_all",
					label = if state.show_all then "Show fewer" else `Show all {#upcoming} planned`,
					style = "ghost",
					on_press = "show_all",
				}))
			end
		end
		if #covered > 0 then
			table.insert(items, ui.section_header({ key = "covered", title = `Covered · {#covered}` }))
			for i = #covered, 1, -1 do
				table.insert(items, lecture_row(covered[i], key_of(covered[i]), nil, state))
			end
		end
	end
	table.insert(items, ui.updated_line({ key = "updated", updated_at = detail.update_time }))
	return ui.lazy_list({ gap = "sm", grow = true }, items)
end

local function plan_sheet(ctx: ScreenCtx, state: State): UiNode | false
	local class_id = state.class_id
	if not class_id then
		return false
	end
	local detail, view = detail_of(ctx, class_id)
	return ui.sheet({ key = "plan", on_dismiss = "close" }, {
		if detail
			then plan(detail, ctx, state)
			else pending("plan", view, "lecture plan", { name = "retry_plan" }),
	})
end

-- Effects ---------------------------------------------------------------------------------------

local function args(pairs: { { string } }): { Kv }
	local out: { Kv } = {}
	for _, pair in pairs do
		table.insert(out, { key = pair[1], value = pair[2] })
	end
	return out
end

local function page_effect(kind: "watch" | "unwatch" | "refresh", page: string, kv: { Kv }): Effect
	if kind == "watch" then
		return { type = "watch_page", page = page, args = kv }
	elseif kind == "unwatch" then
		return { type = "unwatch_page", page = page, args = kv }
	end
	return { type = "refresh_page", page = page, args = kv }
end

local function classes_args(part: string): { Kv }
	return args({ { "course_id", part } })
end

local function detail_args(state: State): { Kv }
	return args({ { "erp_id", state.erp_id or "" }, { "class_id", state.class_id or "" } })
end

local function download(id: string, path: string, name: string): Effect
	return { type = "download_file", id = id, path = path, name = name }
end

--- A safe file name from what the student sees.
local function file_name(...: string): string
	local name = table.concat({ ... }, " ")
	return (string.gsub(string.gsub(name, "[^%w%-_ ]", ""), "%s+", " "))
end

--- The effect id, VTOP path and file name of a download, or nil when `arg` names none.
local function file_of(detail: Detail, class_id: string, kind: string, arg: string): (string?, string?, string?)
	local code = trim(detail.class.course_code)
	if kind == "material" then
		return "material:" .. arg, "/vtop/" .. arg, file_name(code, (string.gsub(string.match(arg, "[^/]+/[^/]+$") or "material", "/", " ")))
	elseif arg == "syllabus" then
		return "file:syllabus", "/vtop/" .. detail.syllabus_path, file_name(code, "syllabus")
	elseif arg == "general" then
		return "file:general", "/vtop/" .. detail.general_materials_path, file_name(code, "general material")
	elseif arg == "all" then
		return "file:all", "/vtop/" .. detail.all_materials_path, file_name(code, "all material")
	elseif arg == "plan" then
		-- VTOP serves the plan for the semester and section named in the query.
		local query = `semesterSubId={text.url_encode(detail.semester_id)}&classId={text.url_encode(class_id)}`
		return "file:plan", "/vtop/academics/common/CoursePlanExcelDownload?" .. query, file_name(code, "course plan")
	end
	return nil, nil, nil
end

local function fresh(ctx: ScreenCtx): State
	return { semester = ctx.semester, filter = "all", show_all = false, busy = {} }
end

local function data_of(ctx: ScreenCtx): Courses?
	local page = ctx.pages.coursepage
	return if page and page.status == "ready" then page.data else nil
end

return screen({
	id = "coursepage",
	title = "Course page",
	icon = "book-open-text",
	group = "academics",
	pages = { "coursepage" },

	init = function(ctx: ScreenCtx): State
		return fresh(ctx)
	end,

	update = function(state: State, event: UiEvent, ctx: ScreenCtx): (State, { Effect }?)
		if state.semester ~= ctx.semester then
			state = fresh(ctx)
		end
		local next = table.clone(state)
		local effects: { Effect } = {}
		if event.type == "select" and event.action.name == "filter" then
			next.filter = if event.id == "material" then "material" else "all"
			log.info("filter", { filter = next.filter })
			return next, nil
		elseif event.type == "effect_done" then
			local at = table.find(state.busy, event.id)
			if not at then
				return state, nil
			end
			next.busy = table.clone(state.busy)
			table.remove(next.busy, at)
			if not event.ok then
				table.insert(effects, {
					type = "toast",
					title = "Couldn't save the file",
					message = event.error,
					tone = "danger",
				} :: Effect)
			end
			return next, effects
		elseif event.type ~= "action" then
			return state, nil
		end
		local name, arg = event.action.name, event.action.arg
		if name == "part" and arg then
			if state.part then
				table.insert(effects, page_effect("unwatch", "course_page_classes", classes_args(state.part)))
			end
			if arg == state.part then
				next.part = nil
			else
				next.part = arg
				table.insert(effects, page_effect("watch", "course_page_classes", classes_args(arg)))
			end
			log.info("part", { open = next.part ~= nil })
		elseif name == "section" and arg then
			local class_id, erp_id = string.match(arg, "^([^|]+)|(.*)$")
			if not class_id then
				return state, nil
			end
			if state.class_id then
				table.insert(effects, page_effect("unwatch", "course_page_detail", detail_args(state)))
			end
			next.class_id, next.erp_id, next.filter, next.show_all, next.busy = class_id, erp_id, "all", false, {}
			table.insert(effects, page_effect("watch", "course_page_detail", detail_args(next)))
			log.info("section")
		elseif name == "close" and state.class_id then
			table.insert(effects, page_effect("unwatch", "course_page_detail", detail_args(state)))
			next.class_id, next.erp_id, next.busy = nil, nil, {}
		elseif name == "retry_sections" and arg then
			table.insert(effects, page_effect("refresh", "course_page_classes", classes_args(arg)))
		elseif name == "retry_plan" and state.class_id then
			table.insert(effects, page_effect("refresh", "course_page_detail", detail_args(state)))
		elseif name == "show_all" then
			next.show_all = not state.show_all
		elseif (name == "file" or name == "material") and arg and state.class_id then
			local class_id: string = state.class_id
			local detail = detail_of(ctx, class_id)
			if not detail then
				return state, nil
			end
			local id, path, file = file_of(detail, class_id, name, arg)
			if not id or not path or not file then
				return state, nil
			end
			if table.find(state.busy, id) then
				return state, nil
			end
			next.busy = table.clone(state.busy)
			table.insert(next.busy, id)
			log.info("download", { kind = name })
			table.insert(effects, download(id, path, file))
		else
			return state, nil
		end
		return next, if #effects > 0 then effects else nil
	end,

	view = function(state: State, ctx: ScreenCtx): UiNode
		if state.semester ~= ctx.semester then
			state = fresh(ctx)
		end
		local data = data_of(ctx)
		local body: UiNode | false = false
		if data then
			local groups = groups_of(data)
			if #groups == 0 then
				body = ui.empty_state({ icon = "book-open", title = "No courses on the course page" })
			else
				local cards: Children = {}
				for _, group in groups do
					table.insert(cards, course_card(group, ctx, state))
				end
				table.insert(cards, ui.updated_line({ key = "updated" }))
				body = ui.lazy_list({ gap = "md" }, cards)
			end
		end
		return ui.column({ gap = "none" }, {
			ui.native_slot({ slot = "semester_picker" }),
			ui.page({ page = "coursepage", pull_to_refresh = true, grow = true }, { body }),
			plan_sheet(ctx, state),
		})
	end,
})
