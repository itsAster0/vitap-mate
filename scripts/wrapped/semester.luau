--!strict
-- Semester Wrapped: interactive multi-slide story summarizing attendance, marks, grades, and
-- timetable for the active semester, with a declarative 120fps celebration backdrop.

local Attendance = import("shared/attendance")
local Gpa = import("shared/gpa")
local Marks = import("shared/marks")
local Timetable = import("shared/timetable")

type State = {
	slide: string,
}

type SlideId = "overview" | "attendance" | "marks" | "grades" | "schedule"

local SLIDES: { { id: SlideId, label: string, icon: string } } = {
	{ id = "overview", label = "Overview", icon = "sparkles" },
	{ id = "attendance", label = "Attendance", icon = "check-circle" },
	{ id = "marks", label = "Marks", icon = "award" },
	{ id = "grades", label = "Grades", icon = "graduation-cap" },
	{ id = "schedule", label = "Schedule", icon = "calendar" },
}

local DAY_LABELS = { "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun" }

local function celebration_draw(accent: DrawColor): UiNode
	return ui.draw({
		key = "celebration",
		aspect = 2.6,
		recipe = {
			layers = {
				draw.gradient({
					stops = {
						{ at = 0, color = accent, alpha = 0.18 },
						{ at = 1, color = "surface", alpha = 0 },
					},
					angle = 135,
				}),
				draw.dot_grid({
					columns = 12,
					r = 0.008,
					color = accent,
					alpha = 0.14,
				}),
				draw.circle({
					x = 0.22,
					y = 0.35,
					r = 0.18,
					color = accent,
					alpha = 0.22,
				}),
				draw.circle({
					x = 0.8,
					y = 0.62,
					r = 0.22,
					color = "primary",
					alpha = 0.16,
				}),
			},
		},
	})
end

local function page_data(ctx: ScreenCtx, name: string): any
	local page = ctx.pages[name]
	if page and page.status == "ready" then
		return page.data
	end
	return nil
end

local function overview_slide(ctx: ScreenCtx): UiNode
	local att = page_data(ctx, "attendance")
	local marks = page_data(ctx, "marks")
	local grades = page_data(ctx, "grades")
	local history = page_data(ctx, "grade_history")
	local tt = page_data(ctx, "timetable")

	local att_courses = if att and att.records then Attendance.courses(att) else nil
	local att_summary = if att_courses and #att_courses > 0 then Attendance.summary(att_courses) else nil
	local course_count = if marks and marks.records then #marks.records else 0
	local gpa_val = if grades and grades.courses then Gpa.semester_summary(grades.courses, history) else nil
	local tt_courses = if tt then #Timetable.courses(tt, Timetable.slots(tt)) else 0

	return ui.column({ key = "overview", gap = "md" }, {
		celebration_draw("primary"),
		ui.hero({
			key = "hero",
			title = if att_summary then `{Attendance.percent_label(att_summary.percent)} Attendance` else "Semester Wrapped",
			subtitle = if ctx.semester then `Highlights for {ctx.semester}` else "Your semester at a glance",
			mood = if att_summary and att_summary.percent < 75 then "caution" else "celebrate",
		}),
		ui.row({ key = "stats", gap = "sm" }, {
			ui.stat_tile({
				key = "courses",
				label = "Courses",
				value = tostring(if tt_courses > 0 then tt_courses else course_count),
				grow = true,
			}),
			ui.stat_tile({
				key = "gpa",
				label = "SGPA",
				value = if gpa_val and gpa_val.gpa then string.format("%.2f", gpa_val.gpa) else "--",
				tone = "accent",
				grow = true,
			}),
		}),
	})
end

local function attendance_slide(ctx: ScreenCtx): UiNode
	local att = page_data(ctx, "attendance")
	if not att or not att.records or #att.records == 0 then
		return ui.empty_state({
			key = "att_empty",
			icon = "check-circle",
			title = "No attendance yet",
			message = "Open Attendance once to include it in your Semester Wrapped.",
		})
	end
	local all = Attendance.courses(att)
	local summary = Attendance.summary(all)
	local items: Children = {}
	local top_count = math.min(#all, 5)
	for i = 1, top_count do
		local course = all[i]
		items[i] = ui.group_item({
			key = `att_{i}_{course.key}`,
			title = course.name,
			supporting = `{course.sessions_attended} of {course.sessions_held} classes`,
			trailing = ui.badge({
				key = "pct",
				label = Attendance.percent_label(course.percent),
				tone = Attendance.TONES[course.band] or "neutral",
			}),
		})
	end
	return ui.column({ key = "attendance", gap = "md" }, {
		celebration_draw(if summary.percent >= 75 then "success" else "warning"),
		ui.hero({
			key = "att_hero",
			title = Attendance.percent_label(summary.percent),
			subtitle = `{summary.attended} of {summary.held} classes attended`,
			mood = if summary.percent >= 75 then "celebrate" else "caution",
		}),
		ui.section_card({ key = "top_courses", title = "Courses" }, {
			ui.list_group({ key = "att_list" }, items),
		}),
	})
end

local function marks_slide(ctx: ScreenCtx): UiNode
	local marks = page_data(ctx, "marks")
	if not marks or not marks.records or #marks.records == 0 then
		return ui.empty_state({
			key = "marks_empty",
			icon = "award",
			title = "No marks yet",
			message = "Your assessment scores will appear here once posted on VTOP.",
		})
	end
	local list = Marks.courses(marks, {})
	local items: Children = {}
	local count = math.min(#list, 6)
	for i = 1, count do
		local course = list[i]
		items[i] = ui.group_item({
			key = `m_{i}_{course.key}`,
			title = course.name,
			supporting = `{course.code} · {course.kind}`,
			trailing = ui.badge({
				key = "score",
				label = `{Marks.marks_label(course.weighted)} / {Marks.marks_label(course.max_weighted)}`,
				tone = Marks.TONES[course.band] or "neutral",
			}),
		})
	end
	return ui.column({ key = "marks", gap = "md" }, {
		celebration_draw("primary"),
		ui.section_card({ key = "marks_card", title = "Scored weightage" }, {
			ui.list_group({ key = "marks_list" }, items),
		}),
	})
end

local function grades_slide(ctx: ScreenCtx): UiNode
	local grades = page_data(ctx, "grades")
	local history = page_data(ctx, "grade_history")
	local sem = if grades and grades.courses then Gpa.semester_summary(grades.courses, history) else nil
	local hist = if history then Gpa.history_summary(history) else nil
	if not sem and not hist then
		return ui.empty_state({
			key = "grades_empty",
			icon = "graduation-cap",
			title = "Grades not published yet",
			message = "Semester GPA and CGPA trends show here once grades arrive.",
		})
	end
	local chart_entries: { ChartEntry } = {}
	if hist and hist.trend then
		for i, point in hist.trend do
			chart_entries[i] = {
				label = point.label,
				value = point.value,
				tone = "accent",
			}
		end
	end
	return ui.column({ key = "grades", gap = "md" }, {
		celebration_draw("success"),
		ui.row({ key = "gpa_row", gap = "sm" }, {
			ui.stat_tile({
				key = "sgpa",
				label = "Semester GPA",
				value = if sem and sem.gpa then string.format("%.2f", sem.gpa) else "--",
				tone = "accent",
				grow = true,
			}),
			ui.stat_tile({
				key = "cgpa",
				label = "CGPA",
				value = if hist and hist.cgpa then string.format("%.2f", hist.cgpa) else "--",
				tone = "success",
				grow = true,
			}),
		}),
		if #chart_entries >= 2
			then ui.section_card({ key = "trend_card", title = "SGPA trend" }, {
				ui.chart({
					key = "sgpa_chart",
					chart = "line",
					points = chart_entries,
					min = 0,
					max = 10,
				}),
			})
			else false,
	})
end

local function schedule_slide(ctx: ScreenCtx): UiNode
	local tt = page_data(ctx, "timetable")
	if not tt then
		return ui.empty_state({
			key = "tt_empty",
			icon = "calendar",
			title = "No timetable yet",
			message = "Open Timetable once to see your weekly class rhythm.",
		})
	end
	local all_slots = Timetable.slots(tt)
	local total_classes = 0
	local busiest_count = 0
	local busiest_label = ""
	local counts: { number } = {}
	for day = 1, 7 do
		local day_slots = Timetable.weekday_slots(all_slots, day)
		local n = #day_slots
		counts[day] = n
		total_classes += n
		if n > busiest_count then
			busiest_count = n
			busiest_label = DAY_LABELS[day] or ""
		end
	end
	local entries: { ChartEntry } = {}
	for day = 1, 7 do
		entries[day] = {
			label = DAY_LABELS[day] or tostring(day),
			value = counts[day] or 0,
			tone = if (counts[day] or 0) == busiest_count and busiest_count > 0 then "accent" else "neutral",
		}
	end
	return ui.column({ key = "schedule", gap = "md" }, {
		celebration_draw("lab"),
		ui.hero({
			key = "tt_hero",
			title = `{total_classes} classes a week`,
			subtitle = if busiest_label ~= "" then `Busiest day: {busiest_label}` else "Steady week",
			mood = "calm",
		}),
		ui.section_card({ key = "week_chart_card", title = "Weekly rhythm" }, {
			ui.chart({
				key = "week_chart",
				chart = "bars",
				points = entries,
				min = 0,
			}),
		}),
	})
end

return screen({
	id = "wrapped",
	title = "Semester Wrapped",
	icon = "sparkles",
	group = "hidden",
	pages = { "attendance", "marks", "grades", "grade_history", "timetable" },

	init = function(_ctx: ScreenCtx): State
		return { slide = "overview" }
	end,

	update = function(state: State, event: UiEvent, _ctx: ScreenCtx): (State, { Effect }?)
		if event.type == "select" and (event.action.name == "slide" or event.action.name == "swipe") then
			return { slide = event.id }, nil
		end
		return state, nil
	end,

	view = function(state: State, ctx: ScreenCtx): UiNode
		local options: { ChoiceOption } = {}
		for i, item in SLIDES do
			options[i] = { id = item.id, label = item.label, icon = item.icon }
		end
		return ui.column({ gap = "none" }, {
			ui.native_slot({ key = "sem_picker", slot = "semester_picker" }),
			ui.page({ key = "wrapped_page", pull_to_refresh = true, grow = true }, {
				ui.column({ key = "body", gap = "sm", grow = true }, {
					ui.connected_choice({
						key = "slide_choice",
						options = options,
						selected = state.slide,
						label_on_selected = true,
						pager = "slides",
						on_select = "slide",
					}),
					ui.pager({
						key = "slides",
						selected = state.slide,
						on_select = "swipe",
						grow = true,
					}, {
						overview_slide(ctx),
						attendance_slide(ctx),
						marks_slide(ctx),
						grades_slide(ctx),
						schedule_slide(ctx),
					}),
				}),
			}),
		})
	end,
})
