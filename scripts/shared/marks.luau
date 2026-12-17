--!strict
-- Marks: each course's assessments with numbers parsed, its weighted total so far, and when the app
-- first saw each mark posted (VTOP dates none). As `rust/vtop-analytics/src/marks.rs`.

-- What `vtop/marks` parses to, `vtop_proto::types::MarksData`: VTOP's text as it is.
export type RawMark = {
	serial: string,
	markstitle: string,
	maxmarks: string,
	weightage: string,
	status: string,
	scoredmark: string,
	weightagemark: string,
	remark: string,
}
export type RawCourse = {
	serial: string,
	coursecode: string,
	coursetitle: string,
	coursetype: string,
	faculity: string,
	slot: string,
	marks: { RawMark },
}
export type MarksData = { records: { RawCourse }, semester_id: string, update_time: number }

--- When each assessment was first seen posted: `<course key>/<title>` to unix seconds.
export type Seen = { [string]: number }

--- 75% or more, 60% to 75%, under 60%.
export type Band = "strong" | "fair" | "low" | "absent" | "not_posted"

export type Assessment = {
	title: string,
	--- nil until posted.
	scored: number?,
	max: number,
	--- The share of the course's 100 it counts for; nil when VTOP gives 0.
	weightage: number?,
	--- What it adds to the course's total: VTOP's, else worked out.
	weighted: number?,
	--- VTOP's own weighted mark, when it sends one.
	reported_weighted: number?,
	--- 0 to 100.
	percent: number?,
	band: Band,
	status: string,
	--- nil when blank or it only repeats the score.
	remark: string?,
	--- Re-marks an earlier assessment of the same title.
	reevaluation: boolean,
	posted_at: number?,
}

--- Theory and lab of an embedded course are two.
export type Course = {
	--- `<code>.theory`, `.lab` or `.project`, as attendance has it.
	key: string,
	code: string,
	name: string,
	--- A project is lab work.
	kind: "theory" | "lab",
	is_project: boolean,
	course_type: string,
	faculty: string,
	slot: string,
	assessments: { Assessment },
	--- Scored so far, out of `max_weighted`. A re-evaluation counts once, the better of the two.
	weighted: number,
	--- The weightage of what was assessed so far, out of 100.
	max_weighted: number,
	--- nil before anything is assessed.
	percent: number?,
	band: Band,
	--- The index of the assessment posted last.
	latest: number?,
}

export type Kind = "all" | "theory" | "lab"

local TONES: { [Band]: Tone } = {
	strong = "success",
	fair = "accent",
	low = "warning",
	absent = "danger",
	not_posted = "neutral",
}

local function trim(raw: string): string
	return raw:match("^%s*(.-)%s*$") or ""
end

local function finite(value: number?): number?
	return if value and math.abs(value) < math.huge then value else nil
end

--- VTOP's cell as a number: "10.65", "15 %". nil when empty or not one; `tonumber` alone takes hex.
local function number(raw: string): number?
	local plain = trim((raw:gsub("%%", "")))
	return if plain:match("^[%d.eE+-]+$") then finite(tonumber(plain)) else nil
end

local function round2(value: number): number
	local scaled = value * 100
	return if finite(scaled) then math.round(scaled) / 100 else value
end

local function band_of(percent: number?): Band
	if not percent then
		return "not_posted"
	end
	return if percent >= 75 then "strong" elseif percent >= 60 then "fair" else "low"
end

--- "SHAIK WASIM AKRAM" to "Shaik Wasim Akram"; mixed case is kept.
local function title_case(raw: string): string
	local name = trim(raw)
	if name ~= name:upper() then
		return name
	end
	local words: { string } = {}
	for word in name:gmatch("%S+") do
		table.insert(words, if word:find(".", 1, true) then word else word:sub(1, 1) .. word:sub(2):lower())
	end
	return table.concat(words, " ")
end

local function classify(course_type: string): "theory" | "lab" | "project"
	local kind = trim(course_type):upper()
	if kind == "EPJ" or kind == "PJT" or kind:find("PROJECT") then
		return "project"
	end
	return if kind == "LO" or kind:find("LA$") or kind:find("LAB") then "lab" else "theory"
end

--- Where "re-evaluation", "re evaluation" or "reevaluation" stands as a word in `lower`.
local function reevaluation_at(lower: string): (number?, number?)
	local from = 1
	while true do
		local first, last = lower:find("re[ %-]*evaluation", from)
		if not first or not last then
			return nil, nil
		end
		if not lower:sub(first - 1, first - 1):find("%w") and not lower:sub(last + 1, last + 1):find("%w") then
			return first, last
		end
		from = first + 1
	end
end

--- What an assessment counts as: its title, without "re-evaluation" unless that is all of it.
local function counts_as(title: string): string
	local function normalized(text: string): string
		return (trim(text):gsub("%s+", " "))
	end
	local lower = title:lower()
	local first, last = reevaluation_at(lower)
	local base = if first and last then normalized(lower:sub(1, first - 1) .. lower:sub(last + 1)) else ""
	return if base ~= "" then base else normalized(lower)
end

local function is_assessed(assessment: Assessment): boolean
	return assessment.scored ~= nil or assessment.band == "absent"
end

local function assessment_of(raw: RawMark, seen_at: (title: string) -> number?): Assessment
	local title = trim(raw.markstitle)
	local scored = number(raw.scoredmark)
	local max = number(raw.maxmarks) or 0
	local weightage = number(raw.weightage)
	if weightage and weightage <= 0 then
		weightage = nil
	end
	local percent = if scored and max > 0 then finite(scored / max * 100) else nil
	local reported = if scored then number(raw.weightagemark) else nil
	local weighted = reported or if percent and weightage then finite(percent / 100 * weightage) else nil
	local status = trim(raw.status)
	local remark = trim(raw.remark)
	local repeats = scored ~= nil and number(remark) == scored
	return {
		title = title,
		scored = scored,
		max = max,
		weightage = weightage,
		weighted = if weighted then round2(weighted) else nil,
		reported_weighted = if reported then round2(reported) else nil,
		percent = percent,
		band = if status:lower() == "absent" then "absent" else band_of(percent),
		status = status,
		remark = if remark == "" or repeats then nil else remark,
		reevaluation = reevaluation_at(title:lower()) ~= nil,
		posted_at = seen_at(title),
	}
end

--- Weighted scored and assessed so far. A re-evaluation counts as the assessment it re-marks, and
--- only the better of the two is kept.
local function totals(assessments: { Assessment }): (number, number)
	local best: { [string]: { gained: number, possible: number } } = {}
	local order: { string } = {}
	for _, assessment in assessments do
		local weightage = assessment.weightage
		if weightage and is_assessed(assessment) then
			local key = counts_as(assessment.title)
			local entry = best[key]
			if not entry then
				entry = { gained = 0, possible = 0 }
				best[key] = entry
				table.insert(order, key)
			end
			entry.gained = math.max(entry.gained, assessment.weighted or 0)
			entry.possible = math.max(entry.possible, weightage)
		end
	end
	-- Summed in the order Rust sums, so the last bit of a percentage cannot round the other way.
	table.sort(order)
	local gained, possible = 0, 0
	for _, key in order do
		gained += best[key].gained
		possible += best[key].possible
	end
	return gained, possible
end

local function course_of(raw: RawCourse, key: string, seen: Seen): Course
	local kind = classify(raw.coursetype)
	local assessments: { Assessment } = {}
	local latest: number? = nil
	local latest_at = 0
	for i, mark in raw.marks do
		local assessment = assessment_of(mark, function(title)
			return seen[key .. "/" .. title]
		end)
		assessments[i] = assessment
		-- Ties (one fetch saw them all) go to the last in order.
		if is_assessed(assessment) and (assessment.posted_at or 0) >= latest_at then
			latest, latest_at = i, assessment.posted_at or 0
		end
	end
	local weighted, max_weighted = totals(assessments)
	local percent = if max_weighted > 0 then finite(weighted / max_weighted * 100) else nil
	return {
		key = key,
		code = trim(raw.coursecode),
		name = trim(raw.coursetitle),
		kind = if kind == "theory" then "theory" else "lab",
		is_project = kind == "project",
		course_type = trim(raw.coursetype),
		faculty = title_case(raw.faculity),
		slot = trim(raw.slot),
		assessments = assessments,
		weighted = round2(weighted),
		max_weighted = round2(max_weighted),
		percent = percent,
		band = band_of(percent),
		latest = latest,
	}
end

--- Every course, in VTOP's order.
local function courses(data: MarksData, seen: Seen): { Course }
	local taken: { [string]: boolean } = {}
	local all: { Course } = {}
	for i, raw in data.records do
		local key = `{trim(raw.coursecode)}.{classify(raw.coursetype)}`
		-- Two rows of one code and kind would share a key.
		if taken[key] then
			key ..= "." .. trim(raw.slot)
		end
		while taken[key] do
			key ..= "+"
		end
		taken[key] = true
		all[i] = course_of(raw, key, seen)
	end
	return all
end

--- `seen` with the fetch time of each posted assessment it did not have, and whether any was new.
local function note_posted(data: MarksData, seen: Seen): (Seen, boolean)
	local noted = table.clone(seen)
	local added = false
	for _, course in courses(data, seen) do
		for _, assessment in course.assessments do
			local id = course.key .. "/" .. assessment.title
			if is_assessed(assessment) and not noted[id] then
				noted[id] = data.update_time
				added = true
			end
		end
	end
	return noted, added
end

local function of_kind(all: { Course }, kind: Kind): { Course }
	if kind == "all" then
		return all
	end
	local some: { Course } = {}
	for _, course in all do
		if course.kind == kind then
			table.insert(some, course)
		end
	end
	return some
end

--- `value` to `places` decimals, half up on its digits as printed: 10.255 is 10.26, which rounding
--- the binary number misses. Trailing zeros go.
local function decimal(value: number, places: number): string
	local digits = tostring(math.abs(value))
	if digits:find("e") then
		digits = string.format("%.10f", math.abs(value))
	end
	local whole, fraction = digits:match("^(%d+)%.?(%d*)$")
	if not whole or not fraction then
		return tostring(value)
	end
	local kept = tonumber(whole .. (fraction .. string.rep("0", places)):sub(1, places)) or 0
	if fraction:sub(places + 1, places + 1) >= "5" then
		kept += 1
	end
	local scale = 10 ^ places
	local text = string.format("%.0f", kept // scale)
	if kept % scale > 0 then
		text ..= "." .. string.format(`%0{places}d`, kept % scale):gsub("0+$", "")
	end
	return if value < 0 and kept > 0 then "-" .. text else text
end

--- "37.3", "40".
local function marks_label(value: number): string
	return decimal(value, 2)
end

local function percent_label(value: number): string
	return decimal(value, 0) .. "%"
end

--- "43 / 50", "Absent" or "Not posted".
local function score_label(assessment: Assessment): string
	if assessment.band == "absent" then
		return "Absent"
	end
	local scored = assessment.scored
	return if scored then `{marks_label(scored)} / {marks_label(assessment.max)}` else "Not posted"
end

--- The weightage not assessed yet.
local function to_come(course: Course): number
	return math.max(0, 100 - course.max_weighted)
end

return {
	TONES = TONES,
	courses = courses,
	note_posted = note_posted,
	of_kind = of_kind,
	is_assessed = is_assessed,
	marks_label = marks_label,
	percent_label = percent_label,
	score_label = score_label,
	to_come = to_come,
}
