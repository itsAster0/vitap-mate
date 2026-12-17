--!strict
-- Use final course records once. The nested attempts are for display only.
export type Course = { course_code: string, grade: string, credits: string?, exam_month: string? }
export type Count = { grade: string, count: number }
export type Summary = {
	gpa: number?, credits: number, credits_registered: number, credits_earned: number,
	counts: { Count }, course_credits: { [number]: number },
}
type History = { records: { Course }, cgpa: { [string]: string } }
export type Session = { month: string, short: string, label: string, courses: { Course }, gpa: number? }

local POINTS: { [string]: number } = { S = 10, A = 9, B = 8, C = 7, D = 6, E = 5, F = 0, N = 0 }
local ORDER = { "S", "A", "B", "C", "D", "E", "F", "N", "P" }

local function trim(s: string): string
	return s:match("^%s*(.-)%s*$") or ""
end

local function grade_points(grade: string): number?
	return POINTS[trim(grade):upper()]
end

local function parse_credits(raw: string): number?
	local n = tonumber(raw:gsub(",", "."):match("%d+%.?%d*") or "")
	return if n and n > 0 and n < math.huge then n else nil
end

local function counts(courses: { Course }): { Count }
	local totals: { [string]: number } = {}
	local order = table.clone(ORDER)
	for _, course in courses do
		local grade = trim(course.grade):upper()
		if grade == "" or grade == "-" then continue end
		if not totals[grade] and not table.find(ORDER, grade) then table.insert(order, grade) end
		totals[grade] = (totals[grade] or 0) + 1
	end
	local out: { Count } = {}
	for _, grade in order do
		if totals[grade] then table.insert(out, { grade = grade, count = totals[grade] }) end
	end
	return out
end

local function summary(courses: { Course }, lookup: { [string]: number }?, history: boolean): Summary
	local credits, points, registered, earned = 0, 0, 0, 0
	local weights: { [number]: number } = {}
	for i, course in courses do
		local credit = parse_credits(course.credits or "") or (if lookup then lookup[trim(course.course_code):upper()] else nil)
		if not credit or registered + credit >= math.huge then continue end
		weights[i] = credit
		registered += credit
		local grade = trim(course.grade):upper()
		local value = grade_points(grade)
		if grade == "P" or (value and value > 0) then earned += credit end
		-- The semester grade view counts N as zero. Historical sessions omit it.
		if not value or (history and grade == "N") or points + value * credit >= math.huge then continue end
		credits += credit
		points += value * credit
	end
	return {
		gpa = if credits > 0 then points / credits else nil, credits = credits, course_credits = weights,
		credits_registered = registered, credits_earned = earned, counts = counts(courses),
	}
end

local function semester_summary(courses: { Course }, history: History?): Summary
	local lookup: { [string]: number } = {}
	if history then
		for _, c in history.records do
			local credit = parse_credits(c.credits or "")
			if credit then lookup[trim(c.course_code):upper()] = credit end
		end
	end
	return summary(courses, lookup, false)
end

local function sessions(records: { Course }): { Session }
	local out: { Session } = {}
	local by_month: { [string]: Session } = {}
	for _, r in records do
		local month = trim(r.exam_month or "")
		if not by_month[month] then
			local session: Session = {
				month = month, courses = {}, label = if month == "" then "Other" else (month:gsub("%-", " ")),
				short = (month:gsub("^([^%-]+)%-%d%d(%d%d)$", "%1 '%2")),
			}
			by_month[month] = session
			table.insert(out, session)
		end
		table.insert(by_month[month].courses, r)
	end
	for _, session in out do session.gpa = summary(session.courses, nil, true).gpa end
	return out
end

local function trend(all: { Session }): { ChartPoint }
	local points: { ChartPoint } = {}
	for _, session in all do
		if session.gpa then table.insert(points, { label = session.short, value = session.gpa }) end
	end
	return points
end

--- Keep the official CGPA and mix separate from the weighted result of the available rows.
local function history_summary(data: History)
	local result = summary(data.records, nil, true)
	local mix: { Count } = {}
	for _, grade in ORDER do
		local count = tonumber(data.cgpa[grade:lower() .. "_grades"] or "")
		if count and count > 0 then table.insert(mix, { grade = grade, count = count }) end
	end
	local all = sessions(data.records)
	return {
		cgpa = tonumber(data.cgpa.cgpa) or result.gpa, calculated_cgpa = result.gpa,
		credits_registered = tonumber(data.cgpa.credits_registered) or result.credits_registered,
		credits_earned = tonumber(data.cgpa.credits_earned) or result.credits_earned,
		counts = result.counts, mix = mix, sessions = all, trend = trend(all),
	}
end

local function projected_cgpa(current: number, completed: number, semester: Summary): number?
	local total = completed + semester.credits
	if current < 0 or current > 10 or completed < 0 or total <= 0 or not semester.gpa then return nil end
	local projected = (current * completed + semester.gpa * semester.credits) / total
	return if projected >= 0 and projected <= 10 then projected else nil
end

return {
	grade_points = grade_points, parse_credits = parse_credits, counts = counts, semester_summary = semester_summary,
	history_summary = history_summary, sessions = sessions, trend = trend, projected_cgpa = projected_cgpa,
}
