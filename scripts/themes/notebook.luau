--!strict
-- Notebook: a kept college notebook by day, a chalkboard by night. Design: `themes/notebook`.
--
-- The ink is `primary` (fountain-pen navy, or chalk blue), the margin `danger` and the highlighter
-- `warning`, so each turns to its chalk colour in the dark.

-- The same keys as the app's own pack, so where a student left a slider still counts.
local LINES = "notebook.lines"
local HIGHLIGHTER = "notebook.highlighter"
local INK = "notebook.ink"
local WARMTH = "notebook.warmth"

-- The phone the pack's dp are for.
local WIDTH = 411
local HEIGHT = 913
-- A top bar's recipe is drawn over this much of the bar, and the rule is the last 6 dp of it.
local BAR = 64
-- The pack draws its atmosphere at this strength.
local INTENSITY = 0.6
-- The page's graph paper, and the ruling on a sheet.
local GRID = 18
local RULE = 22

type Knobs = { lines: number, highlighter: number, ink: number, warmth: number }

--- Follows a slider while it moves; `rest` is what is left of it at 0.
local function with(key: string, rest: number): { DrawAnim }
	return { { prop = "alpha", source = { type = "param", key = key }, from = rest, to = 1 } }
end

--- A number from 0 to 1 for the `i`th of something, the same on every phone and every start.
local function hash(i: number, a: number, b: number, m: number): number
	return ((i * a + b) % m) / m
end

-- Paper surfaces ---------------------------------------------------------------------------------

--- A sheet `width` by `height` dp: warm paper, blue ruling and a red margin when `ruled`, an inked
--- edge, and a folded corner of `ear` dp.
local function sheet(width: number, height: number, ruled: boolean, ear: number, knobs: Knobs): DrawRecipe
	local layers: { DrawLayer } = {
		draw.gradient({
			stops = { { at = 0, color = "warning", alpha = 1 }, { at = 1, color = "warning", alpha = 0.4 } },
			angle = 90,
			alpha = 0.07 * knobs.warmth,
		}),
	}
	if ruled and knobs.lines > 0.02 then
		local count = math.max(1, math.floor((height - 30) / RULE) + 1)
		table.insert(
			layers,
			draw.lines({
				count = count,
				color = "primary",
				alpha = 0.2 * knobs.lines,
				stroke = "hairline",
				anims = with(LINES, 0),
			})
		)
		local x = 10 / width
		table.insert(
			layers,
			draw.line({
				from = { x = x, y = 0 },
				to = { x = x, y = 1 },
				color = "danger",
				alpha = 0.3 * knobs.lines,
				anims = with(LINES, 0),
			})
		)
	end
	table.insert(
		layers,
		draw.rect({
			x = 0,
			y = 0,
			w = 1,
			h = 1,
			color = "primary",
			alpha = 0.35 + 0.45 * knobs.ink,
			stroke = if knobs.ink > 0.5 then "medium" else "thin",
		})
	)
	if ear > 0 then
		local x, y = 1 - ear / width, ear / height
		table.insert(
			layers,
			draw.path({
				points = { { x = x, y = 0 }, { x = x, y = y }, { x = 1, y = y } },
				closed = true,
				color = "muted",
				alpha = 0.18,
			})
		)
		table.insert(
			layers,
			draw.path({
				points = { { x = x, y = 0 }, { x = x, y = y }, { x = 1, y = y } },
				closed = true,
				color = "primary",
				alpha = 0.5,
				stroke = "hairline",
			})
		)
	end
	return { layers = layers }
end

--- A double rule under the title with a margin tick on the left and an inked nib star in the middle.
local function ruled_header(knobs: Knobs): DrawRecipe
	local function y(dp: number): number
		return 1 - (6 - dp) / BAR
	end
	local inset, gap = 16 / WIDTH, 12 / WIDTH
	local rule = 0.3 + 0.55 * knobs.lines
	local layers: { DrawLayer } = {}
	for _, at in { y(1.4), y(4.6) } do
		for _, side in { -1, 1 } do
			table.insert(
				layers,
				draw.line({
					from = { x = 0.5 + side * (0.5 - inset), y = at },
					to = { x = 0.5 + side * gap, y = at },
					color = "primary",
					alpha = 0.6 * rule,
					stroke = if knobs.ink > 0.5 then "thin" else "hairline",
				})
			)
		end
	end
	local tick = inset + 10 / WIDTH
	table.insert(
		layers,
		draw.line({ from = { x = tick, y = y(0) }, to = { x = tick, y = y(6) }, color = "danger", alpha = 0.8 })
	)
	local arm, waist = 4 / WIDTH, 0.9 / WIDTH
	local aspect = WIDTH / BAR
	local points: { DrawPoint } = {}
	for k = 0, 7 do
		local angle = math.pi / 4 * k - math.pi / 2
		local r = if k % 2 == 0 then arm else waist
		table.insert(points, { x = 0.5 + r * math.cos(angle), y = y(3) + r * math.sin(angle) * aspect })
	end
	table.insert(layers, draw.path({ points = points, closed = true, color = "warning", alpha = 0.92 }))
	for _, side in { -1, 1 } do
		table.insert(
			layers,
			draw.circle({ x = 0.5 + side * 8 / WIDTH, y = y(3), r = 0.9 / BAR, color = "primary", alpha = 0.6 * rule })
		)
	end
	return { layers = layers }
end

local function surfaces(knobs: Knobs): { { role: ThemeSurfaceRole, recipe: DrawRecipe } }
	return {
		{ role = "card", recipe = sheet(380, 120, true, 14, knobs) },
		{ role = "panel", recipe = sheet(380, 64, true, 0, knobs) },
		{ role = "tile", recipe = sheet(180, 110, false, 0, knobs) },
		{ role = "tile_primary", recipe = sheet(180, 110, false, 14, knobs) },
		{ role = "chip", recipe = sheet(90, 32, false, 0, knobs) },
		{ role = "dialog", recipe = sheet(312, 200, false, 14, knobs) },
		{ role = "toast", recipe = sheet(380, 64, false, 0, knobs) },
		{ role = "top_bar", recipe = ruled_header(knobs) },
	}
end

-- Atmosphere -------------------------------------------------------------------------------------

--- Graph paper over the top half of the page and a margin that fades down it, with paper flecks by
--- day, chalk dust by night, drifting slowly up.
local function atmosphere(knobs: Knobs): DrawRecipe
	-- The grid's own canvas, moved half a screen up, so the page below the header stays clean.
	local half: DrawAnim = { prop = "translate_y", source = { type = "param", key = LINES }, from = -0.5, to = -0.5 }
	local layers: { DrawLayer } = {
		draw.dot_grid({
			columns = math.round(WIDTH / GRID),
			r = 0.8 / WIDTH,
			color = "primary",
			alpha = 0.3 * knobs.lines * INTENSITY,
			anims = { half },
		}),
	}
	local margin = 22 / WIDTH
	for i = 0, 2 do
		table.insert(
			layers,
			draw.line({
				from = { x = margin, y = 0.5 * i / 3 },
				to = { x = margin, y = 0.5 * (i + 1) / 3 },
				color = "danger",
				alpha = 0.14 * knobs.lines * INTENSITY * (1 - i / 3),
				anims = with(LINES, 0),
			})
		)
	end
	-- Dust rises a screen in one to two minutes.
	for i, size in { 1.2, 2 } do
		table.insert(
			layers,
			draw.particles({
				count = 10 - 3 * i,
				seed = 40 + i,
				r = size / WIDTH,
				dy = -0.006 - 0.004 * i,
				color = "on_surface",
				alpha = 0.3 * INTENSITY,
			})
		)
	end
	-- A few flecks catch the light: short slanted dashes in highlighter.
	if knobs.highlighter > 0.01 then
		for i = 0, 5 do
			-- From just below the page to just above it, so none appears or vanishes on it.
			local x = hash(i, 73, 19, 101)
			local len = (2 + 3 * hash(i, 59, 13, 89)) / WIDTH
			local phase = hash(i, 59, 13, 89)
			table.insert(
				layers,
				draw.line({
					from = { x = x - len, y = 1.02 + len * WIDTH / HEIGHT / 2 },
					to = { x = x + len, y = 1.02 - len * WIDTH / HEIGHT / 2 },
					color = "warning",
					alpha = 0.35 * INTENSITY * (0.5 + 0.5 * knobs.highlighter),
					stroke = "medium",
					anims = {
						{
							prop = "translate_y",
							source = { type = "time", period_ms = 70000 + 9000 * i },
							from = 0,
							to = -1.05,
							phase = phase,
						},
						{
							prop = "translate_x",
							source = { type = "time", period_ms = 11000 + 2500 * i },
							from = -8 / WIDTH,
							to = 8 / WIDTH,
							curve = "sine",
							phase = phase,
						},
					},
				})
			)
		end
	end
	return { layers = layers }
end

return theme({
	id = "notebook",
	title = "Notebook",
	tagline = "Ruled paper, fountain ink & highlighter",
	badge = "Paper",
	params = {
		{ key = LINES, label = "Ruled lines", default_value = 0.55, min = 0, max = 1 },
		{ key = HIGHLIGHTER, label = "Highlighter", default_value = 0.70, min = 0, max = 1 },
		{ key = INK, label = "Ink weight", default_value = 0.60, min = 0, max = 1 },
		{ key = WARMTH, label = "Paper warmth", default_value = 0.55, min = 0, max = 1 },
	},
	recipe = function(params)
		local knobs: Knobs = {
			lines = params[LINES],
			highlighter = params[HIGHLIGHTER],
			ink = params[INK],
			warmth = params[WARMTH],
		}
		return {
			-- Fountain-pen navy, #1B365D.
			seed = { hue = 258, chroma = 0.55 },
			font = "serif",
			motion = "gentle",
			surfaces = surfaces(knobs),
			atmosphere = atmosphere(knobs),
		}
	end,
})
