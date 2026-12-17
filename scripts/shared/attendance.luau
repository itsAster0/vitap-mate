--!strict
-- Attendance: each course against VTOP's 75%, what can be skipped or must be attended, and "what if".
-- As `rust/vtop-analytics/src/records/attendance.rs`.

-- What `vtop/attendance` parses to, `vtop_proto::types::AttendanceData`: VTOP's text as it is.
export type RawCourse = {
	serial: string,
	category: string,
	course_name: string,
	course_code: string,
	course_type: string,
	faculty_detail: string,
	classes_attended: string,
	total_classes: string,
	attendance_percentage: string,
	attendence_fat_cat: string,
	debar_status: string,
	course_id: string,
}
export type AttendanceData = { records: { RawCourse }, semester_id: string, update_time: number }

--- `safe` can miss a class, `edge` can't, `low` is under 75%, `none` has had no classes.
export type Band = "safe" | "edge" | "low" | "debarred" | "none"

--- Theory and lab of an embedded course are two.
export type Course = {
	--- `<code>.theory`, `.lab` or `.project`, as marks has it.
	key: string,
	code: string,
	name: string,
	--- VTOP counts a project as theory here.
	kind: "theory" | "lab",
	faculty: string,
	--- VTOP's counts. A lab session is two.
	attended: number,
	total: number,
	--- The same in sessions, without the classes VTOP lists but has not posted.
	sessions_attended: number,
	sessions_held: number,
	sessions_unposted: number,
	--- VTOP's percentage, else worked out.
	percent: number,
	reported_percent: number?,
	safe: boolean,
	can_skip: number,
	must_attend: number,
	--- "Can skip 2 labs", "Attend 3", "Don't skip".
	advice: string,
	band: Band,
	debarred: boolean,
	--- "Debarred for CAT-II · Clear for FAT after 2 more".
	debar_line: string?,
	--- VTOP's words; empty for "-".
	raw_debar_status: string,
}

--- A course after attending and skipping some more, in sessions. Exact, not VTOP's rounded figure.
export type Projection = {
	base_percent: number,
	percent: number,
	safe: boolean,
	attended: number,
	total: number,
	--- Cut to one decimal, so 74.96 never reads as 75: "74.9".
	base_label: string,
	label: string,
	--- "+1.2", "−15"; nil when it did not move.
	delta_label: string?,
}

--- All courses as one, each weighing as many sessions as it held. VTOP has no such figure.
export type Summary = {
	attended: number,
	held: number,
	percent: number,
	label: string,
	low: number,
	debarred: number,
}

export type Filter = "all" | "theory" | "lab" | "low"

--- VTOP debars a course below this percentage.
local THRESHOLD = 75

local TONES: { [Band]: Tone } = {
	safe = "success",
	edge = "warning",
	low = "danger",
	debarred = "danger",
	none = "neutral",
}

local function trim(raw: string): string
	return raw:match("^%s*(.-)%s*$") or ""
end

--- A count as VTOP writes it; 0 when it is not one.
local function count(raw: string): number
	local value = tonumber(trim(raw):match("^%+?%d+$") or "") or 0
	return if value <= 2147483647 then value else 0
end

--- "79%" as 79. nil when empty or not a number; `tonumber` alone takes hex.
local function percent_of(raw: string): number?
	local plain = trim((raw:gsub("%%", "")))
	local value = if plain:match("^[%d.eE+-]+$") then tonumber(plain) else nil
	return if value and math.abs(value) < math.huge then value else nil
end

-- Reading a course ------------------------------------------------------------------------------

local function classify(course_type: string): "theory" | "lab" | "project"
	local kind = trim(course_type):upper()
	if kind == "EPJ" or kind == "PJT" or kind:find("PROJECT") then
		return "project"
	end
	return if kind == "LO" or kind:find("LA$") or kind:find("LAB") then "lab" else "theory"
end

--- "SWE2006 - Database Systems - Embedded Lab" to "SWE2006" and "Database Systems".
local function split_name(full: string, code: string): (string, string)
	local parts = full:split(" - ")
	for i, part in parts do
		parts[i] = trim(part)
	end
	if #parts == 1 then
		return trim(code), trim(full)
	end
	return parts[1], table.concat(parts, " - ", 2, math.max(2, #parts - 1))
end

--- "PRASHANTH KUMAR - SCOPE" to "Prashanth Kumar"; mixed case is kept.
local function person_name(raw: string): string
	local name = trim(raw:match("^(.+)%-") or raw)
	if name ~= name:upper() then
		return name
	end
	local words: { string } = {}
	for word in name:gmatch("%S+") do
		table.insert(words, if word:find(".", 1, true) then word else word:sub(1, 1) .. word:sub(2):lower())
	end
	return table.concat(words, " ")
end

local ROMAN: { [string]: string } = { ["1"] = "I", ["2"] = "II", ["3"] = "III", ["4"] = "IV" }

--- "CAT - II" and "cat2" to "CAT-II".
local function exam_name(raw: string): string
	local kind = trim(raw)
	local lower = kind:lower()
	if lower == "final assessment test" or lower == "fat" then
		return "FAT"
	end
	local number = lower:match("^cat%s*%-*%s*(.-)$")
	if number and ROMAN[number] then
		return "CAT-" .. ROMAN[number]
	elseif number and number:match("^[ivx]+$") then
		return "CAT-" .. number:upper()
	end
	return (kind:gsub(" %- ", "-"))
end

--- The total VTOP's whole-number percentage is over: the largest that gives it, rounded up as VTOP
--- rounds. Its total counts classes not posted yet, its percentage does not.
local function counted_total(attended: number, total: number, reported: number?): number
	if reported and reported % 1 == 0 then
		for counted = total, math.max(attended, 1), -1 do
			if (attended * 100 + counted - 1) // counted == reported then
				return counted
			end
		end
	end
	return total
end

--- " lab" or " labs" after a count of labs; nothing for theory.
local function labs(lab: boolean, n: number): string
	return if not lab then "" elseif n == 1 then " lab" else " labs"
end

type Standing = { safe: boolean, can_skip: number, must_attend: number, advice: string }

--- VTOP's percentage decides safe or not, as it is what debars. The counts only say by how much.
local function standing(attended: number, held: number, reported: number?, lab: boolean): Standing
	if held == 0 then
		return { safe = true, can_skip = 0, must_attend = 0, advice = "No classes yet" }
	end
	local over = 100 * attended - THRESHOLD * held
	local safe = if reported then reported >= THRESHOLD else over >= 0
	if not safe then
		local must_attend = math.max(1, math.ceil(-over / (100 - THRESHOLD)))
		return {
			safe = false,
			can_skip = 0,
			must_attend = must_attend,
			advice = `Attend {must_attend}{labs(lab, must_attend)}`,
		}
	end
	local can_skip = math.max(0, over // THRESHOLD)
	return {
		safe = true,
		can_skip = can_skip,
		must_attend = 0,
		advice = if can_skip == 0 then "Don't skip" else `Can skip {can_skip}{labs(lab, can_skip)}`,
	}
end

--- "CAT - II : Debarred & Permitted" to "Debarred for CAT-II · Permitted · Clear for FAT". nil when
--- not debarred.
local function debar_line(raw: string, plan: Standing, lab: boolean): string?
	local lower = raw:lower()
	if not lower:find("debar") then
		return nil
	end
	local exam = exam_name(raw:match("^([^:]*):") or "")
	local parts = { if exam ~= "" then "Debarred for " .. exam else "Debarred" }
	if lower:find("permit") then
		table.insert(parts, "Permitted")
	end
	local next_exam = if exam == "CAT-I" then "CAT-II" elseif exam == "CAT-II" then "FAT" else nil
	if next_exam then
		local n = plan.must_attend
		table.insert(parts, `Clear for {next_exam}` .. if plan.safe then "" else ` after {n}{labs(lab, n)} more`)
	end
	return table.concat(parts, " · ")
end

local function course_of(raw: RawCourse): Course
	local kind = classify(raw.course_type)
	local lab = kind == "lab"
	local attended, total = count(raw.classes_attended), count(raw.total_classes)
	local reported = percent_of(raw.attendance_percentage)
	local counted = counted_total(attended, total, reported)
	-- Labs meet in two-period sessions, which VTOP counts twice.
	local periods = if lab then 2 else 1
	local sessions_attended, sessions_held = attended // periods, math.ceil(counted / periods)
	local plan = standing(sessions_attended, sessions_held, reported, lab)
	local code, name = split_name(raw.course_name, raw.course_code)
	local line = debar_line(raw.debar_status, plan, lab)
	local debar_status = trim(raw.debar_status)
	return {
		key = `{code}.{kind}`,
		code = code,
		name = name,
		kind = if lab then "lab" else "theory",
		faculty = person_name(raw.faculty_detail),
		attended = attended,
		total = total,
		sessions_attended = sessions_attended,
		sessions_held = sessions_held,
		sessions_unposted = math.ceil((total - counted) / periods),
		percent = reported or if counted > 0 then attended / counted * 100 else 0,
		reported_percent = reported,
		safe = plan.safe,
		can_skip = plan.can_skip,
		must_attend = plan.must_attend,
		advice = plan.advice,
		band = if line
			then "debarred"
			elseif total == 0 then "none"
			elseif not plan.safe then "low"
			elseif plan.can_skip == 0 then "edge"
			else "safe",
		debarred = line ~= nil,
		debar_line = line,
		raw_debar_status = if debar_status == "-" then "" else debar_status,
	}
end

--- Every course, in VTOP's order.
local function courses(data: AttendanceData): { Course }
	local taken: { [string]: boolean } = {}
	local all: { Course } = {}
	for i, raw in data.records do
		local course = course_of(raw)
		-- Two rows of one code and kind would share a key.
		while taken[course.key] do
			course.key ..= "+"
		end
		taken[course.key] = true
		all[i] = course
	end
	return all
end

-- Working with courses --------------------------------------------------------------------------

--- `percent` in whole tenths, cut and not rounded. The nudge takes up float error.
local function tenths(percent: number): number
	return math.floor(percent * 10 + 1e-6)
end

--- 749 as "74.9", 750 as "75".
local function tenths_label(value: number): string
	return if value % 10 == 0 then `{value // 10}` else `{value // 10}.{value % 10}`
end

--- After attending `attend` more, missing `skip` more and turning `od` absences into present.
local function project(course: Course, attend: number, skip: number, od: number): Projection
	local base_attended, base_held = course.sessions_attended, course.sessions_held
	local base_percent = if base_held > 0 then base_attended * 100 / base_held else 0
	local attended, total = base_attended + attend + od, base_held + attend + skip
	if total == 0 then
		attended = 0
	end
	local percent = if total > 0 then attended * 100 / total else 0
	local delta = tenths(percent) - tenths(base_percent)
	return {
		base_percent = base_percent,
		percent = percent,
		safe = attended * 100 >= total * THRESHOLD,
		attended = attended,
		total = total,
		base_label = tenths_label(tenths(base_percent)),
		label = tenths_label(tenths(percent)),
		delta_label = if delta == 0
			then nil
			else (if delta > 0 then "+" else "−") .. tenths_label(math.abs(delta)),
	}
end

local function summary(all: { Course }): Summary
	local attended, held, low, debarred = 0, 0, 0, 0
	for _, course in all do
		attended += course.sessions_attended
		held += course.sessions_held
		if course.band == "low" then
			low += 1
		elseif course.band == "debarred" then
			debarred += 1
		end
	end
	local percent = if held > 0 then attended * 100 / held else 0
	return {
		attended = attended,
		held = held,
		percent = percent,
		label = tenths_label(tenths(percent)),
		low = low,
		debarred = debarred,
	}
end

--- `low` is every course under 75% or debarred.
local function matching(all: { Course }, filter: Filter): { Course }
	local some: { Course } = {}
	for _, course in all do
		local low = course.band == "low" or course.band == "debarred"
		if filter == "all" or course.kind == filter or (filter == "low" and low) then
			table.insert(some, course)
		end
	end
	return some
end

--- "79%", halves up.
local function percent_label(percent: number): string
	return `{math.round(percent)}%`
end

return {
	THRESHOLD = THRESHOLD,
	TONES = TONES,
	courses = courses,
	project = project,
	summary = summary,
	matching = matching,
	percent_label = percent_label,
}
