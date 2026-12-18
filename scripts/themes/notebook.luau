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

-- A top bar's recipe is drawn over this much of the bar, and the rule is the last 6 dp of it.
local BAR = 64
-- shortcut: the nib star centres on the bar, so it is drawn on the bar's canvas and made round for a
-- phone's bar, this many times as wide as it is high; draw it in dp once a layer can be placed from
-- the centre.
local BAR_ASPECT = 411 / BAR
-- The pack draws its atmosphere at this strength.
local INTENSITY = 0.6
-- The page's graph paper and the ruling on a sheet, in dp, and at most how many fit.
local GRID = 18
local RULE = 22
local MAX_CELLS = 80
local MAX_RULES = 48
-- Past the far edge of any surface, which clips what reaches beyond it.
local FAR = 4096
-- A hair in from the right or bottom edge: a dp `x` or `y` counts from there only when negative.
local EDGE = -0.01

type Knobs = { lines: number, highlighter: number, ink: number, warmth: number, still: boolean }

--- Follows a slider while it moves; `rest` is what is left of it at 0.
local function with(key: string, rest: number): { DrawAnim }
	return { draw.anim({ prop = "alpha", source = draw.param(key), from = rest, to = 1 }) }
end

--- A number from 0 to 1 for the `i`th of something, the same on every phone and every start.
local function hash(i: number, a: number, b: number, m: number): number
	return ((i * a + b) % m) / m
end

-- Paper surfaces ---------------------------------------------------------------------------------

--- A sheet of any size: warm paper, blue ruling every 22 dp and a red margin when `ruled`, an inked
--- edge, and a folded corner of `ear` dp.
local function sheet(ruled: boolean, ear: number, knobs: Knobs): DrawRecipe
	local layers: { DrawLayer } = {
		draw.gradient({
			stops = { { at = 0, color = "warning", alpha = 1 }, { at = 1, color = "warning", alpha = 0.4 } },
			angle = 90,
			alpha = 0.07 * knobs.warmth,
		}),
	}
	if ruled and knobs.lines > 0.02 then
		table.insert(
			layers,
			draw.lines({
				count = MAX_RULES,
				pitch_dp = RULE,
				color = "primary",
				alpha = 0.2 * knobs.lines,
				stroke = "hairline",
				anims = with(LINES, 0),
			})
		)
		table.insert(
			layers,
			draw.line({
				from = { x = 10, y = 0 },
				to = { x = 10, y = FAR },
				unit = "dp",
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
		-- In from the right edge.
		local fold: { DrawPoint } = { { x = -ear, y = 0 }, { x = -ear, y = ear }, { x = EDGE, y = ear } }
		table.insert(layers, draw.path({ points = fold, closed = true, unit = "dp", color = "muted", alpha = 0.18 }))
		table.insert(
			layers,
			draw.path({
				points = fold,
				closed = true,
				unit = "dp",
				color = "primary",
				alpha = 0.5,
				stroke = "hairline",
			})
		)
	end
	return { layers = layers }
end

--- A double rule under the title, the lower one dotted as a guide, with a margin tick on the left
--- and an inked nib star in the middle.
local function ruled_header(knobs: Knobs): DrawRecipe
	-- `dp` up from the bar's bottom edge, on its canvas.
	local function y(dp: number): number
		return 1 - (6 - dp) / BAR
	end
	-- Of the bar's width: where the rules end, and the gap they leave the star.
	local inset, gap = 0.039, 0.029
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
					dash = if at > y(3) then "dotted" else "solid",
				})
			)
		end
	end
	-- 26 dp in from the left, down to the bar's bottom edge.
	table.insert(
		layers,
		draw.line({ from = { x = 26, y = -6 }, to = { x = 26, y = EDGE }, unit = "dp", color = "danger", alpha = 0.8 })
	)
	local arm, waist = 4 / BAR / BAR_ASPECT, 0.9 / BAR / BAR_ASPECT
	local points: { DrawPoint } = {}
	for k = 0, 7 do
		local angle = math.pi / 4 * k - math.pi / 2
		local r = if k % 2 == 0 then arm else waist
		table.insert(points, { x = 0.5 + r * math.cos(angle), y = y(3) + r * math.sin(angle) * BAR_ASPECT })
	end
	table.insert(layers, draw.path({ points = points, closed = true, color = "warning", alpha = 0.92 }))
	for _, side in { -1, 1 } do
		table.insert(
			layers,
			draw.circle({ x = 0.5 + side * 0.019, y = y(3), r = 0.9 / BAR, color = "primary", alpha = 0.6 * rule })
		)
	end
	return { layers = layers }
end

local function surfaces(knobs: Knobs): { { role: ThemeSurfaceRole, recipe: DrawRecipe } }
	return {
		{ role = "card", recipe = sheet(true, 14, knobs) },
		{ role = "panel", recipe = sheet(true, 0, knobs) },
		{ role = "tile", recipe = sheet(false, 0, knobs) },
		{ role = "tile_primary", recipe = sheet(false, 14, knobs) },
		{ role = "chip", recipe = sheet(false, 0, knobs) },
		{ role = "dialog", recipe = sheet(false, 14, knobs) },
		{ role = "toast", recipe = sheet(false, 0, knobs) },
		{ role = "top_bar", recipe = ruled_header(knobs) },
	}
end

-- Atmosphere -------------------------------------------------------------------------------------

--- Graph paper over the top half of the page and a margin that fades down it, with paper flecks by
--- day, chalk dust by night, drifting slowly up. The paper keeps its 18 dp squares on any screen.
local function atmosphere(knobs: Knobs): DrawRecipe
	-- The grid's own canvas, moved half a screen up, so the page below the header stays clean.
	local half = draw.anim({ prop = "translate_y", source = draw.param(LINES), from = -0.5, to = -0.5 })
	local layers: { DrawLayer } = {
		draw.dot_grid({
			columns = MAX_CELLS,
			pitch_dp = GRID,
			r = 0.8,
			unit = "dp",
			color = "primary",
			alpha = 0.3 * knobs.lines * INTENSITY,
			anims = { half },
		}),
	}
	-- The margin, 22 dp in, fading over its first 456 dp.
	for i = 0, 2 do
		table.insert(
			layers,
			draw.line({
				from = { x = 22, y = 152 * i },
				to = { x = 22, y = 152 * (i + 1) },
				unit = "dp",
				color = "danger",
				alpha = 0.14 * knobs.lines * INTENSITY * (1 - i / 3),
				anims = with(LINES, 0),
			})
		)
	end
	-- Dust rises a screen in one to two minutes, in dp a second.
	for i, size in { 1.2, 2 } do
		table.insert(
			layers,
			draw.particles({
				count = 10 - 3 * i,
				seed = 40 + i,
				r = size,
				dy = if knobs.still then 0 else -(5.5 + 3.65 * i),
				unit = "dp",
				color = "on_surface",
				alpha = 0.3 * INTENSITY,
			})
		)
	end
	-- A few flecks catch the light: short slanted dashes in highlighter. Still, they would only sit
	-- at the bottom of the page.
	if knobs.highlighter > 0.01 and not knobs.still then
		for i = 0, 5 do
			-- In dp from the left or right edge, just above the bottom one; they rise in canvases from
			-- just below the page to just above it, so none appears or vanishes on it.
			local x = 16 + 180 * hash(i, 73, 19, 101)
			x = if i % 2 == 0 then x else -x
			local len = 2 + 3 * hash(i, 59, 13, 89)
			local phase = hash(i, 59, 13, 89)
			table.insert(
				layers,
				draw.line({
					from = { x = x - len, y = -1 },
					to = { x = x + len, y = -1 - len },
					unit = "dp",
					color = "warning",
					alpha = 0.35 * INTENSITY * (0.5 + 0.5 * knobs.highlighter),
					stroke = "medium",
					anims = {
						draw.anim({
							prop = "translate_y",
							source = draw.time(70000 + 9000 * i),
							from = 0.03,
							to = -1.03,
							phase = phase,
						}),
						draw.anim({
							prop = "translate_x",
							source = draw.time(11000 + 2500 * i),
							from = -0.02,
							to = 0.02,
							curve = "sine",
							phase = phase,
						}),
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
	recipe = function(params, env)
		local knobs: Knobs = {
			lines = params[LINES],
			highlighter = params[HIGHLIGHTER],
			ink = params[INK],
			warmth = params[WARMTH],
			still = env.reduced_motion,
		}
		return {
			-- Fountain-pen navy, #1B365D.
			seed = { hue = 258, chroma = 0.55 },
			font = "serif",
			motion = "gentle",
			surfaces = surfaces(knobs),
			-- Paper over black lights pixels that were off; the sheets keep their ruling there.
			atmosphere = if env.pure_black then nil else atmosphere(knobs),
		}
	end,
})
