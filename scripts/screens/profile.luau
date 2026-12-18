--!strict
-- Profile: who the student is on VTOP, where they stay, how to reach them and their parents, and every
-- other field VTOP has, folded by section. Everything can be copied. Design: `features/profile`.

type Field = { label: string, value: string }
type Group = { title: string, fields: { Field } }
type Section = { title: string, groups: { Group } }
type Data = {
	name: string,
	registration_number: string,
	vit_email: string,
	program: string,
	school: string,
	sections: { Section },
	update_time: number,
}

--- The folded parts that are open, by key.
type State = { open: { string } }

-- The engine refuses a text over 2,000 bytes and a tree over 1,500 nodes. Every field costs one node,
-- so only a VTOP page gone wrong would reach this.
local MAX_TEXT = 600
local MAX_FIELDS = 900

local WARM: Tone = "warning"

-- Reading VTOP's fields -------------------------------------------------------------------------

local NO_VALUE = { [""] = true, ["-"] = true, ["—"] = true, ["NA"] = true, ["N/A"] = true }

local function trim(text: string): string
	return (string.match(text, "^%s*(.-)%s*$") or "")
end

local function has_value(value: string): boolean
	return NO_VALUE[string.upper(trim(value))] == nil
end

--- Cut at a whole character.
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

local MINOR = { ["and"] = true, of = true, the = true, ["for"] = true, to = true, ["in"] = true, at = true, on = true, by = true }
--- Short words that are words, not abbreviations.
local SHORT = { YES = true, NO = true, MR = true, MRS = true, DR = true, ST = true, RD = true, OPP = true, BED = true }

local function nice_word(word: string, first: boolean, all_caps: boolean): string
	local lower = string.lower(word)
	if not first and MINOR[lower] then
		return lower
	end
	local letters = string.gsub(string.upper(word), "[^A-Z]", "")
	local digits = string.find(word, "%d") ~= nil
	if all_caps and letters ~= "" and #letters <= 3 and not SHORT[letters] and not MINOR[lower] and not digits then
		return string.upper(word)
	end
	local at = string.find(lower, "%a")
	if not at or string.find(string.sub(lower, 1, at - 1), "%d") then
		return lower
	end
	return string.sub(lower, 1, at - 1) .. string.upper(string.sub(lower, at, at)) .. string.sub(lower, at + 1)
end

--- VTOP's all-caps values in title case. Emails and mixed case stay, and so do short abbreviations as MPC.
local function nice_case(value: string): string
	local text = string.gsub(string.gsub(trim(value), ",", ", "), ",  ", ", ")
	local all_caps = text == string.upper(text)
	if string.find(text, "@", 1, true) or (not all_caps and text ~= string.lower(text)) then
		return text
	end
	local words = string.split(text, " ")
	for i, word in words do
		words[i] = nice_word(word, i == 1, all_caps)
	end
	return table.concat(words, " ")
end

--- "EMP.ID(IF EMPLOYED IN VIT)" to "Emp. ID (if employed in VIT)".
local function nice_label(label: string): string
	local text = string.lower(trim(label))
	text = string.gsub(text, "no%.of%.", "")
	text = string.gsub(text, "emp%.id%(", "emp. id (")
	local words: { string } = {}
	for word in string.gmatch(text, "%S+") do
		table.insert(words, if word == "vit" or word == "vit)" or word == "id" then string.upper(word) else word)
	end
	text = table.concat(words, " ")
	return string.upper(string.sub(text, 1, 1)) .. string.sub(text, 2)
end

local function without_suffix(title: string, suffix: string): string
	local text = trim(title)
	return if string.sub(string.upper(text), -#suffix) == suffix then trim(string.sub(text, 1, -#suffix - 1)) else text
end

local function initials(name: string): string
	local letters = ""
	for word in string.gmatch(name, "%S+") do
		letters ..= string.upper(string.match(word, "%a") or "")
		if #letters == 2 then
			break
		end
	end
	return letters
end

--- The first shown value labelled `label` in `groups`.
local function value_of(groups: { Group }, label: string): string?
	for _, group in groups do
		for _, field in group.fields do
			if string.upper(trim(field.label)) == label and has_value(field.value) then
				return trim(field.value)
			end
		end
	end
	return nil
end

--- Numbers that are the student's alone stay masked until tapped.
local function is_secret(label: string): boolean
	local upper = string.upper(label)
	return string.find(upper, "AADHA", 1, true) ~= nil
		or (string.find(upper, "ACCOUNT", 1, true) ~= nil and string.find(upper, "N[OU]") ~= nil)
end

-- Sorting the sections out ----------------------------------------------------------------------

type Parts = {
	hostel: { Group },
	personal: { Group },
	addresses: { Group },
	parents: { Group },
	--- What no card above shows, by VTOP's section.
	details: { Section },
}

local function parts_of(data: Data): Parts
	local parts: Parts = { hostel = {}, personal = {}, addresses = {}, parents = {}, details = {} }
	for _, section in data.sections do
		local title = string.upper(section.title)
		local function is(word: string): boolean
			return string.find(title, word, 1, true) ~= nil
		end
		if is("PROCTOR") then
			continue -- The mentor has a screen of their own.
		end
		local rest: { Group } = {}
		for _, group in section.groups do
			local group_title = string.upper(group.title)
			if is("PERSONAL") and string.find(group_title, "ADDRESS", 1, true) then
				table.insert(parts.addresses, group)
			elseif is("FAMILY") and string.find(group_title, "DETAILS", 1, true) then
				table.insert(parts.parents, group)
			else
				table.insert(rest, group)
			end
		end
		if is("HOSTEL") then
			parts.hostel = rest
		end
		if is("PERSONAL") then
			parts.personal = rest
		end
		table.insert(parts.details, { title = section.title, groups = rest })
	end
	return parts
end

--- "MH-2 · Room 101" over "4 Bed AC · Non-Veg Mess"; nil without a room.
local function hostel_lines(groups: { Group }): (string?, string?)
	local room = value_of(groups, "ROOM NO.")
	if not room then
		return nil, nil
	end
	local title = `Room {room}`
	local block = value_of(groups, "BLOCK NAME")
	if block then
		-- "MH-2 (MH-2) (MH-2 - Block )".
		title = `{trim(string.split(block, "(")[1])} · {title}`
	end
	local line: { string } = {}
	local bed = value_of(groups, "BED TYPE")
	if bed then
		-- "4- BED -AC".
		local words: { string } = {}
		for _, word in string.split(bed, "-") do
			if trim(word) ~= "" then
				table.insert(words, trim(word))
			end
		end
		table.insert(line, nice_case(table.concat(words, " ")))
	end
	local mess = value_of(groups, "MESS INFORMATION")
	if mess then
		-- "Non-Veg Mess Fee - ".
		local name = without_suffix((string.gsub(mess, "[%s%-]+$", "")), "FEE")
		if has_value(name) then
			table.insert(line, name)
		end
	end
	return title, if #line > 0 then table.concat(line, " · ") else nil
end

--- The lines in VTOP's order, the pincode after the state, India last.
local function address_text(group: Group): string
	local lines: { string } = {}
	local pincode: string? = nil
	for _, field in group.fields do
		local label = string.upper(field.label)
		if
			not has_value(field.value)
			or string.find(label, "PHONE", 1, true)
			or string.find(label, "EMAIL", 1, true)
			or string.find(label, "WHATSAPP", 1, true)
		then
			continue
		end
		if string.find(label, "PIN", 1, true) then
			pincode = trim(field.value)
		else
			local line = string.gsub(nice_case(field.value), "[%s,]+$", "")
			table.insert(lines, line)
		end
	end
	local country = if #lines > 1 and string.lower(lines[#lines]) == "india" then table.remove(lines) else nil
	if pincode and #lines > 0 then
		lines[#lines] ..= " " .. pincode
	end
	if country then
		table.insert(lines, country)
	end
	return table.concat(lines, ", ")
end

-- Rows ------------------------------------------------------------------------------------------

type Contact = { key: string, label: string, value: string, icon: Icon, url: string }

local function contact(key: string, label: string, value: string): Contact
	local digits = string.gsub(value, "%D", "")
	if string.find(value, "@", 1, true) then
		return { key = key, label = label, value = value, icon = "mail", url = `mailto:{value}` }
	elseif key == "whatsapp" then
		return {
			key = key,
			label = label,
			value = value,
			icon = "message-circle",
			url = `https://wa.me/{if #digits == 10 then "91" .. digits else digits}`,
		}
	end
	return { key = key, label = label, value = value, icon = "phone", url = `tel:{digits}` }
end

local function contact_row(row: Contact, tone: Tone): UiNode
	local text = clip(row.value)
	return ui.info_row({
		key = row.key,
		icon = row.icon,
		label = row.label,
		text = text,
		tone = tone,
		copy = text,
		on_press = { name = "open_url", arg = row.url },
	})
end

local function contacts_of(data: Data, parts: Parts): { Contact }
	local rows: { Contact } = {}
	if has_value(data.vit_email) then
		table.insert(rows, contact("vit_email", "VIT email", trim(data.vit_email)))
	end
	local mobile = value_of(parts.personal, "MOBILE NUMBER")
	if mobile then
		table.insert(rows, contact("mobile", "Mobile", mobile))
	end
	local whatsapp = value_of(parts.personal, "PARENT WHATSAPP NUMBER") or value_of(parts.addresses, "PARENT WHATSAPP NUMBER")
	if whatsapp then
		table.insert(rows, contact("whatsapp", "Parent WhatsApp", whatsapp))
	end
	local email = value_of(parts.addresses, "EMAIL")
	if email and email ~= trim(data.vit_email) then
		table.insert(rows, contact("personal_email", "Personal email", email))
	end
	return rows
end

--- The header of a part that folds, with the number of fields in it while closed.
local function fold_header(key: string, title: string, count: number, open: boolean): UiNode
	return ui.group_item({
		key = key,
		title = title,
		value = if open then nil else tostring(count),
		trailing = ui.icon({ icon = if open then "chevron-up" else "chevron-down", tone = "neutral" }),
		on_press = { name = "toggle", arg = key },
	})
end

local function field_rows(fields: { Field }): (Children, number)
	local rows: Children = {}
	local repeats: { [string]: number } = {}
	for _, field in fields do
		-- VTOP may list a label twice.
		local nth = (repeats[field.label] or 0) + 1
		repeats[field.label] = nth
		table.insert(rows, ui.group_item({
			key = `{field.label}.{nth}`,
			title = clip(nice_label(field.label)),
			value = clip(nice_case(field.value)),
			copy = true,
			secret = is_secret(field.label),
		}))
	end
	return rows, #rows
end

local function parent_card(group: Group, key: string, open: boolean): UiNode
	local relation = nice_case(without_suffix(group.title, "DETAILS"))
	local name: string? = nil
	for _, field in group.fields do
		if string.sub(string.upper(trim(field.label)), -4) == "NAME" and has_value(field.value) then
			name = trim(field.value)
			break
		end
	end
	local groups = { group }
	local occupation = value_of(groups, "OCCUPATION")
	local mobile, email = value_of(groups, "MOBILE NUMBER"), value_of(groups, "EMAIL")
	local more: { Field } = {}
	for _, field in group.fields do
		local value = trim(field.value)
		if has_value(value) and value ~= name and value ~= occupation and value ~= mobile and value ~= email then
			table.insert(more, field)
		end
	end
	local shown = nice_case(name or relation)
	local fold = "more." .. key
	return ui.list_group({ key = key }, {
		ui.group_item({
			key = "who",
			title = clip(shown),
			supporting = clip(if occupation then `{relation} · {nice_case(occupation)}` else relation),
			lead = ui.badge({ label = initials(shown), tone = WARM }),
		}),
		if mobile then contact_row(contact("mobile", "Mobile", mobile), "accent") else false,
		if email then contact_row(contact("email", "Email", email), "accent") else false,
		#more > 0 and fold_header(fold, "More", #more, open),
		#more > 0 and open and ui.column({ key = "fields", gap = "xs" }, (field_rows(more))),
	})
end

--- The name is in the header and the contacts have a card.
local SHOWN_ABOVE = { ["STUDENT NAME"] = true, ["MOBILE NUMBER"] = true, ["PARENT WHATSAPP NUMBER"] = true }

--- "EDUCATIONAL INFORMATION" to "Education", "BANK INFORMATION" to "Bank details".
local function details_title(title: string): string
	local name = nice_label(without_suffix(title, "INFORMATION"))
	return if name == "Educational" then "Education" else `{name} details`
end

local DETAIL_ICONS: { [string]: Icon } = {
	Education = "graduation-cap",
	["Family details"] = "users",
	["Hostel details"] = "bed-double",
	["Bank details"] = "banknote",
}

local function details(parts: Parts, state: State): Children
	local cards: Children = {}
	local room = MAX_FIELDS
	for i, section in parts.details do
		local title = details_title(section.title)
		local groups: { Group } = {}
		local count = 0
		for _, group in section.groups do
			local fields: { Field } = {}
			for _, field in group.fields do
				if has_value(field.value) and not SHOWN_ABOVE[string.upper(trim(field.label))] then
					table.insert(fields, field)
				end
			end
			count += #fields
			if #fields > 0 then
				table.insert(groups, { title = trim(group.title), fields = fields })
			end
		end
		if count == 0 then
			continue
		end
		local key = `details.{i}.{section.title}`
		local open = table.find(state.open, key) ~= nil and count <= room
		local icon: Icon = "user"
		local named = DETAIL_ICONS[title]
		if named then
			icon = named
		end
		local blocks: Children = {
			ui.group_item({
				key = "header",
				title = clip(title),
				icon = icon,
				value = if open then nil else tostring(count),
				trailing = ui.icon({ icon = if open then "chevron-up" else "chevron-down", tone = "neutral" }),
				on_press = { name = "toggle", arg = key },
			}),
		}
		if open then
			room -= count
			for g, group in groups do
				table.insert(blocks, ui.column({ key = `group.{g}.{group.title}`, gap = "xs" }, {
					group.title ~= "" and ui.text({ text = clip(nice_case(group.title)), style = "label_medium", tone = "accent" }),
					ui.column({ gap = "xs" }, (field_rows(group.fields))),
				}))
			end
		end
		table.insert(cards, ui.list_group({ key = key, title = if #cards == 0 then "More details" else nil }, blocks))
	end
	return cards
end

-- The screen ------------------------------------------------------------------------------------

local function header(data: Data, parts: Parts): UiNode
	local name = nice_case(data.name)
	local room, stay = hostel_lines(parts.hostel)
	local regno = trim(data.registration_number)
	return ui.column({ key = "header", gap = "sm" }, {
		ui.hero({ title = clip(name), subtitle = if has_value(data.program) then clip(trim(data.program)) else nil, mood = "live" }, {
			has_value(data.school) and ui.text({ text = clip(trim(data.school)), style = "body_small", tone = "accent" }),
			ui.row({ gap = "sm", align = "center", wrap = true }, {
				ui.icon({ icon = "circle-user", circle = true, tone = "accent" }),
				initials(name) ~= "" and ui.badge({ label = initials(name), tone = "accent", solid = true }),
				has_value(regno) and ui.button({
					label = clip(regno),
					icon = "copy",
					style = "tonal",
					small = true,
					on_press = { name = "copy", arg = "regno" },
				}),
			}),
		}),
		if room
			then ui.list_group({}, {
				ui.group_item({ title = clip(room), supporting = if stay then clip(stay) else nil, icon = "bed-double", tone = "lab" }),
			})
			else false,
	})
end

local function body(data: Data, state: State): UiNode
	local parts = parts_of(data)
	local rows: Children = { header(data, parts) }

	local contacts: Children = {}
	for _, row in contacts_of(data, parts) do
		table.insert(contacts, contact_row(row, "accent"))
	end
	if #contacts > 0 then
		table.insert(rows, ui.list_group({ key = "contacts", title = "Contact" }, contacts))
	end

	local addresses: Children = {}
	for i, group in parts.addresses do
		local text = clip(address_text(group))
		if text ~= "" then
			table.insert(addresses, ui.info_row({
				key = group.title,
				icon = if i == 1 then "map-pin" else "house",
				label = nice_case(without_suffix(group.title, "ADDRESS")),
				text = text,
				tone = "accent",
				copy = text,
			}))
		end
	end
	if #addresses > 0 then
		table.insert(rows, ui.list_group({ key = "addresses", title = "Addresses" }, addresses))
	end

	for i, group in parts.parents do
		local key = `parent.{i}.{group.title}`
		if i == 1 then
			table.insert(rows, ui.section_header({ key = "parents", title = "Parents" }))
		end
		table.insert(rows, parent_card(group, key, table.find(state.open, "more." .. key) ~= nil))
	end
	for _, card in details(parts, state) do
		table.insert(rows, card)
	end
	table.insert(rows, ui.updated_line({ key = "updated" }))
	return ui.lazy_list({ gap = "md" }, rows)
end

local function data_of(ctx: ScreenCtx): Data?
	local page = ctx.pages.profile
	return if page and page.status == "ready" then page.data else nil
end

return screen({
	id = "profile",
	title = "Profile",
	icon = "circle-user",
	group = "campus",
	pages = { "profile" },

	init = function(_ctx: ScreenCtx): State
		return { open = {} }
	end,

	update = function(state: State, event: UiEvent, ctx: ScreenCtx): (State, { Effect }?)
		if event.type ~= "action" then
			return state, nil
		end
		local name, arg = event.action.name, event.action.arg
		if name == "toggle" and arg then
			local open = table.clone(state.open)
			local at = table.find(open, arg)
			if at then
				table.remove(open, at)
			else
				table.insert(open, arg)
			end
			log.info(if at then "collapse" else "expand")
			return { open = open }, nil
		elseif name == "open_url" and arg then
			return state, { { type = "open_url", url = arg } }
		elseif name == "copy" and arg == "regno" then
			local data = data_of(ctx)
			if data then
				return state,
					{
						{ type = "copy", text = trim(data.registration_number) },
						{ type = "haptic", style = "confirm" },
						{ type = "toast", title = "Registration number copied", tone = "success" },
					}
			end
		end
		return state, nil
	end,

	view = function(state: State, ctx: ScreenCtx): UiNode
		local data = data_of(ctx)
		local content: UiNode | false = false
		if data then
			content = if data.name == "" and #data.sections == 0
				then ui.empty_state({ icon = "circle-user", title = "No profile yet", message = "Pull down to check VTOP again." })
				else body(data, state)
		end
		return ui.page({ page = "profile", pull_to_refresh = true }, { content })
	end,
})
