--!strict
-- Mentor: the faculty member VTOP assigned the student, with a tap to call, mail or copy, and the
-- messages they posted, which VTOP keeps for about a week. Design: `features/profile`, its mentor tab.

type Field = { label: string, value: string }
type Data = { details: { Field }, messages: { { fields: { Field } } }, update_time: number }

type State = { more: boolean }

-- The engine refuses a text over 2,000 bytes and a tree over 1,500 nodes: a long message is drawn in
-- parts, and only the newest messages are.
local PART_BYTES = 1800
local MAX_PARTS = 6
local MAX_MESSAGES = 60

local NO_VALUE = { [""] = true, ["-"] = true, ["—"] = true, ["NA"] = true, ["N/A"] = true }

local function trim(text: string): string
	return (string.match(text, "^%s*(.-)%s*$") or "")
end

local function has_value(value: string): boolean
	return NO_VALUE[string.upper(trim(value))] == nil
end

--- Pieces of at most `PART_BYTES`, cut at a space when there is one and never inside a character.
local function parts_of(text: string): { string }
	local parts: { string } = {}
	local rest = text
	while #rest > PART_BYTES and #parts < MAX_PARTS - 1 do
		local cut = PART_BYTES
		while cut > 0 and bit32.band(string.byte(rest, cut + 1) or 0, 0xC0) == 0x80 do
			cut -= 1
		end
		local space = string.find(string.sub(rest, 1, cut), "%s[^%s]*$")
		if space and space > PART_BYTES / 2 then
			cut = space
		end
		table.insert(parts, trim(string.sub(rest, 1, cut)))
		rest = trim(string.sub(rest, cut + 1))
	end
	if #rest > PART_BYTES then
		local cut = PART_BYTES
		while cut > 0 and bit32.band(string.byte(rest, cut + 1) or 0, 0xC0) == 0x80 do
			cut -= 1
		end
		rest = string.sub(rest, 1, cut) .. "…"
	end
	table.insert(parts, rest)
	return parts
end

local function clip(text: string): string
	return parts_of(text)[1] .. (if #text > PART_BYTES then "…" else "")
end

local function initials(name: string): string
	local letters = ""
	for word in string.gmatch(name, "%S+") do
		local lower = string.lower((string.gsub(word, "%A", "")))
		if lower ~= "" and lower ~= "dr" and lower ~= "prof" and lower ~= "mr" and lower ~= "mrs" and lower ~= "ms" then
			letters ..= string.upper(string.sub(lower, 1, 1))
			if #letters == 2 then
				break
			end
		end
	end
	return letters
end

--- The first detail whose label holds `word`.
local function detail(data: Data, word: string): string?
	for _, field in data.details do
		if string.find(string.lower(field.label), word, 1, true) and has_value(field.value) then
			return trim(field.value)
		end
	end
	return nil
end

--- A serial number column, as "Sl.No.".
local function is_serial(label: string): boolean
	local letters = string.gsub(string.lower(label), "%A", "")
	return letters == "slno" or letters == "sno" or letters == "no"
end

type Message = { body: string, meta: { string } }

--- The column headed "message", else the longest; the others under it as "Date: 01-Nov-2026".
local function message_of(fields: { Field }): Message?
	local shown: { Field } = {}
	for _, field in fields do
		if has_value(field.value) and not is_serial(field.label) then
			table.insert(shown, field)
		end
	end
	local body: Field? = nil
	for _, field in shown do
		if string.find(string.lower(field.label), "message", 1, true) then
			body = field
			break
		end
	end
	if not body then
		for _, field in shown do
			if not body or #field.value > #body.value then
				body = field
			end
		end
	end
	if not body then
		return nil
	end
	local meta: { string } = {}
	for _, field in shown do
		if field ~= body then
			local label = trim(field.label)
			table.insert(meta, clip(if label == "" then trim(field.value) else `{label}: {trim(field.value)}`))
		end
	end
	return { body = trim(body.value), meta = meta }
end

local function message_card(message: Message, key: string): UiNode
	local blocks: Children = {}
	for i, part in parts_of(message.body) do
		table.insert(blocks, ui.text({ key = `part.{i}`, text = part, style = "body_medium" }))
	end
	for i, line in message.meta do
		table.insert(blocks, ui.text({ key = `meta.{i}`, text = line, style = "label_medium", tone = "neutral" }))
	end
	-- The copy button copies at most one text's length.
	table.insert(blocks, ui.row({ key = "copy", align = "end" }, {
		ui.icon_button({ icon = "copy", label = "Copy message", style = "plain", on_press = { name = "copy_message", arg = key } }),
	}))
	return ui.section_card({ key = key }, { ui.column({ gap = "xs" }, blocks) })
end

local SHOWN = { "name", "designation", "email", "mobile", "cabin", "department" }

local function mentor_card(data: Data, name: string, open: boolean): UiNode
	local lines: { string } = {}
	for _, word in { "designation", "department" } do
		local line = detail(data, word)
		if line then
			table.insert(lines, clip(line))
		end
	end
	local cabin, mobile, email = detail(data, "cabin"), detail(data, "mobile"), detail(data, "email")
	local intercom = detail(data, "intercom")
	local more: Children = {}
	for i, field in data.details do
		local label = string.lower(field.label)
		local shown = false
		for _, word in SHOWN do
			shown = shown or string.find(label, word, 1, true) ~= nil
		end
		if not shown and has_value(field.value) then
			table.insert(more, ui.group_item({
				key = `{i}.{field.label}`,
				title = clip(trim(field.label)),
				value = clip(trim(field.value)),
				copy = true,
			}))
		end
	end
	return ui.list_group({ key = "mentor", title = "Mentor" }, {
		ui.column({ key = "who", gap = "sm" }, {
			ui.row({ gap = "md", align = "center" }, {
				ui.badge({ label = initials(name), tone = "lab", solid = true }),
				ui.column({ gap = "none", grow = true }, {
					ui.text({ text = clip(name), style = "title_large", emphasized = true }),
					#lines > 0 and ui.text({ text = table.concat(lines, " · "), style = "body_small", tone = "lab" }),
				}),
			}),
			if cabin
				then ui.button({
					label = clip(`Cabin {cabin}`),
					icon = "map-pin",
					style = "tonal",
					small = true,
					on_press = { name = "copy", arg = cabin },
				})
				else false,
		}),
		if mobile
			then ui.info_row({
				key = "mobile",
				icon = "phone",
				label = "Mobile",
				text = clip(mobile),
				tone = "lab",
				copy = clip(mobile),
				on_press = { name = "open_url", arg = "tel:" .. string.gsub(mobile, "[^%d+]", "") },
			})
			else false,
		if email
			then ui.info_row({
				key = "email",
				icon = "mail",
				label = "Email",
				text = clip(email),
				tone = "lab",
				copy = clip(email),
				on_press = { name = "open_url", arg = "mailto:" .. email },
			})
			else false,
		if intercom
			then ui.info_row({ key = "intercom", icon = "hash", label = "Intercom", text = clip(intercom), tone = "lab", copy = clip(intercom) })
			else false,
		#more > 0 and ui.group_item({
			key = "more",
			title = "More",
			value = if open then nil else tostring(#more),
			trailing = ui.icon({ icon = if open then "chevron-up" else "chevron-down", tone = "lab" }),
			on_press = "more",
		}),
		#more > 0 and open and ui.column({ key = "fields", gap = "xs" }, more),
	})
end

local function body(data: Data, state: State): UiNode
	local rows: Children = {}
	local messages: { Message } = {}
	for _, row in data.messages do
		local message = message_of(row.fields)
		if message and #messages < MAX_MESSAGES then
			table.insert(messages, message)
		end
	end
	if #messages > 0 then
		table.insert(rows, ui.section_header({ key = "messages", title = `Messages · {#data.messages}` }))
		for i, message in messages do
			table.insert(rows, message_card(message, `message.{i}`))
		end
	end
	local name = detail(data, "name")
	if name then
		table.insert(rows, mentor_card(data, name, state.more))
	else
		table.insert(rows, ui.empty_state({ key = "none", icon = "user-x", title = "No mentor assigned" }))
	end
	if #messages == 0 and name then
		table.insert(rows, ui.list_group({ key = "no_messages" }, {
			ui.info_row({ icon = "inbox", text = "No messages from your mentor", tone = "neutral" }),
		}))
	end
	table.insert(rows, ui.updated_line({ key = "updated", updated_at = data.update_time }))
	return ui.lazy_list({ gap = "sm" }, rows)
end

local function refresh(): { Effect }
	return { { type = "refresh_page", page = "mentor" } }
end

return screen({
	id = "mentor",
	title = "Mentor",
	icon = "contact",
	group = "campus",
	pages = { "mentor" },

	init = function(_ctx: ScreenCtx): State
		return { more = false }
	end,

	update = function(state: State, event: UiEvent, ctx: ScreenCtx): (State, { Effect }?)
		if event.type == "refresh" then
			return state, refresh()
		elseif event.type ~= "action" then
			return state, nil
		end
		local name, arg = event.action.name, event.action.arg
		if name == "more" then
			return { more = not state.more }, nil
		elseif name == "retry" then
			log.info("retry")
			return state, refresh()
		elseif name == "open_url" and arg then
			return state, { { type = "open_url", url = arg } }
		elseif name == "copy" and arg then
			return state, { { type = "copy", text = arg }, { type = "haptic", style = "confirm" } }
		elseif name == "copy_message" and arg then
			local page = ctx.pages.mentor
			local at = tonumber(string.match(arg, "^message%.(%d+)$"))
			if page and page.status == "ready" and at then
				-- The same messages as on screen: those that read as one, in order.
				local seen = 0
				for _, row in (page.data :: Data).messages do
					local message = message_of(row.fields)
					if message then
						seen += 1
						if seen == at then
							return state,
								{
									{ type = "copy", text = clip(message.body) },
									{ type = "haptic", style = "confirm" },
								}
						end
					end
				end
			end
		end
		return state, nil
	end,

	view = function(state: State, ctx: ScreenCtx): UiNode
		local page = ctx.pages.mentor
		-- The app does not draw this page's states for a script yet, so they are drawn here.
		local content: UiNode
		if page and page.status == "ready" then
			content = body(page.data, state)
		elseif page and page.status == "failed" then
			content = ui.empty_state({
				icon = "cloud-off",
				title = "Couldn't load your mentor",
				message = clip(page.message),
				below = ui.button({ label = "Try again", icon = "refresh-cw", style = "tonal", on_press = "retry" }),
			})
		else
			content = ui.empty_state({ icon = "hourglass", title = "Loading your mentor…" })
		end
		return ui.page({ pull_to_refresh = true }, { content })
	end,
})
