--!strict
-- Cyberpunk: a neon HUD over a night city, with a grid that falls away into a floor. Design:
-- `themes/cyberpunk`.
--
-- Cyan is the theme and marks what is live. The hot second colour is only decoration, so it takes
-- `danger` and not `accent`: an accent that close to red would read as a warning.

-- The same keys as the app's own pack, so where a student left a slider still counts.
local GLOW = "cyber.glow"
local BEVEL = "cyber.bevel"
local SCAN = "cyber.scan"
local CHROMA = "cyber.chroma"

-- A top bar's recipe is drawn over this much of the bar, and the rule is the last 6 dp of it.
local BAR = 64
-- The pack draws its atmosphere at this strength.
local INTENSITY = 0.6
-- Where the flat grid meets the floor, and the point above it that the floor's rays leave.
local HORIZON = 0.7
local VANISHING = 0.62
-- shortcut: the floor's perspective centres on the screen, so the grid above it is on the canvas
-- too, this many cells across and down (about 32 dp on a phone); move it to a 32 dp pitch once a
-- layer can stop at another's edge.
local GRID_COLUMNS, GRID_ROWS = 12, 20
-- The beam crosses the screen once.
local SWEEP_MS = 16000
-- A CRT line every so many dp, and at most how many: enough for a tablet's height, within the 512
-- points a recipe has beside the grid and telemetry.
local SCANLINE = 6
local MAX_SCANLINES = 200
-- Past the right edge of any screen: a dp `x` this large is off it.
local FAR = 4096

type Knobs = { glow: number, scan: number, chroma: number, still: boolean }

--- Follows a slider while it moves; `rest` is what is left of it at 0.
local function with(key: string, rest: number): { DrawAnim }
	return { draw.anim({ prop = "alpha", source = draw.param(key), from = rest, to = 1 }) }
end

-- HUD frames -------------------------------------------------------------------------------------

--- An L `reach` dp long along two edges, in the top left corner or, with `far`, the bottom right. In
--- dp, where a negative `x` or `y` counts in from the right or bottom edge.
local function tick(far: boolean, reach: number, ink: DrawColor, alpha: number): DrawLayer
	local s = if far then -1 else 1
	return draw.path({
		points = { { x = s, y = s * (1 + reach) }, { x = s, y = s }, { x = s * (1 + reach), y = s } },
		unit = "dp",
		color = ink,
		alpha = alpha,
		stroke = "bold",
	})
end

--- A lit rim, a sheen from above and a tick in two corners, each `reach` dp long on a surface of
--- any size.
local function hud(reach: number, rim: number, ink: DrawColor, knobs: Knobs): DrawRecipe
	local sheen = 0.07 * (0.4 + 0.6 * knobs.glow)
	local layers: { DrawLayer } = {
		draw.gradient({
			stops = { { at = 0, color = ink, alpha = sheen }, { at = 0.7, color = ink, alpha = 0 } },
			angle = 90,
		}),
		-- The surface clips the outer half of it.
		draw.rect({ x = 0, y = 0, w = 1, h = 1, color = ink, alpha = rim, stroke = "medium" }),
		tick(false, reach, ink, 0.55 + 0.45 * knobs.glow),
	}
	if knobs.chroma > 0.01 then
		table.insert(layers, tick(true, reach, "danger", 0.9 * knobs.chroma))
	end
	return { layers = layers }
end

--- A hairline that drops into a bracket foot at each end, with status dashes beside the feet and a
--- diamond in the gap at its middle. The feet and dashes are in dp from their edge; what reaches
--- the middle is on the bar's canvas.
local function top_bar(knobs: Knobs): DrawRecipe
	-- `dp` up from the bar's bottom edge, on its canvas.
	local function y(dp: number): number
		return 1 - (6 - dp) / BAR
	end
	local run, gap = 0.011, 0.017
	local layers: { DrawLayer } = {}
	for _, side in { 1, -1 } do
		-- A negative dp `x` counts in from the right edge, so the right foot starts a hair inside it.
		local foot: { DrawPoint } = { { x = if side > 0 then 0 else -0.01, y = -0.5 }, { x = side * 4.5, y = -5 } }
		local edge = if side > 0 then run else 1 - run
		local line: { DrawPoint } = { { x = edge, y = y(1) }, { x = 0.5 - side * gap, y = y(1) } }
		for _, glow in { true, false } do
			local alpha, stroke: "bold" | "thin" = if glow then 0.22 * knobs.glow else 0.8, if glow then "bold" else "thin"
			table.insert(layers, draw.path({ points = foot, unit = "dp", alpha = alpha, stroke = stroke }))
			table.insert(layers, draw.path({ points = line, alpha = alpha, stroke = stroke }))
		end
	end
	-- Status dashes: four fading on the left, a warning and two more on the right.
	local function dashes(from: number, to: number, color: DrawColor, alpha: number, dash: boolean): DrawLayer
		return draw.line({
			from = { x = from, y = -1.5 },
			to = { x = to, y = -1.5 },
			unit = "dp",
			dash = if dash then "dashed" else "solid",
			color = color,
			alpha = alpha,
		})
	end
	table.insert(layers, dashes(10.5, 10.5 + 29, "primary", 0.4, true))
	table.insert(layers, dashes(-10.5, -15.5, "warning", 0.8, false))
	table.insert(layers, dashes(-18.5, -39.5, "primary", 0.35, true))
	table.insert(
		layers,
		draw.path({
			points = {
				{ x = 0.5, y = y(0.4) },
				{ x = 0.5063, y = y(3) },
				{ x = 0.5, y = y(5.6) },
				{ x = 0.4937, y = y(3) },
			},
			closed = true,
			color = "danger",
			alpha = 0.5 + 0.5 * knobs.chroma,
		})
	)
	return { layers = layers }
end

local function surfaces(knobs: Knobs): { { role: ThemeSurfaceRole, recipe: DrawRecipe } }
	local row: DrawRecipe = {
		layers = { draw.rect({ x = 0, y = 0, w = 1, h = 1, color = "outline", alpha = 0.4, stroke = "medium" }) },
	}
	return {
		{ role = "card", recipe = hud(14, 0.36, "primary", knobs) },
		-- Rows stack up, so theirs is only a frame.
		{ role = "panel", recipe = row },
		{ role = "chip", recipe = row },
		{ role = "tile", recipe = hud(9, 0.36, "primary", knobs) },
		{ role = "tile_primary", recipe = hud(11, 0.45, "on_primary", knobs) },
		{ role = "dialog", recipe = hud(18, 0.65, "primary", knobs) },
		{ role = "sheet", recipe = hud(18, 0.36, "primary", knobs) },
		{ role = "toast", recipe = hud(10, 0.65, "primary", knobs) },
		{ role = "top_bar", recipe = top_bar(knobs) },
	}
end

-- Atmosphere -------------------------------------------------------------------------------------

--- `count` parallel lines as one path: it turns around just off the screen, or along the horizon.
local function weave(count: number, ends: (index: number) -> (DrawPoint, DrawPoint)): { DrawPoint }
	local points: { DrawPoint } = {}
	for i = 1, count do
		local a, b = ends(i)
		table.insert(points, if i % 2 == 1 then a else b)
		table.insert(points, if i % 2 == 1 then b else a)
	end
	return points
end

--- A grid down to the horizon, and the floor in perspective below it.
local function grid(layers: { DrawLayer })
	local cell_x, cell_y = 1 / GRID_COLUMNS, HORIZON / GRID_ROWS
	local function wire(points: { DrawPoint }, alpha: number)
		table.insert(layers, draw.path({ points = points, alpha = alpha * INTENSITY, stroke = "hairline" }))
	end
	wire(
		weave(GRID_COLUMNS - 1, function(i)
			return { x = i * cell_x, y = -0.01 }, { x = i * cell_x, y = HORIZON }
		end),
		0.05
	)
	wire(
		weave(GRID_ROWS - 1, function(i)
			return { x = -0.01, y = i * cell_y }, { x = 1.01, y = i * cell_y }
		end),
		0.05
	)
	-- How far out a ray already is at the horizon, of where it lands.
	local reach = (HORIZON - VANISHING) / (1 - VANISHING)
	local rays = 8
	wire(
		weave(2 * rays + 1, function(i)
			local out = (i - rays - 1) * 1.6 * 1.8 * cell_x
			return { x = 0.5 + out * reach, y = HORIZON }, { x = 0.5 + out, y = 1.01 }
		end),
		0.08
	)
	local bands = 9
	wire(
		weave(bands, function(i)
			local y = HORIZON + (1 - HORIZON) * (i / bands) ^ 2
			return { x = -0.01, y = y }, { x = 1.01, y = y }
		end),
		0.08
	)
	table.insert(
		layers,
		draw.line({ from = { x = 0, y = HORIZON }, to = { x = 1, y = HORIZON }, alpha = 0.15 * INTENSITY })
	)
end

--- A chamfered bracket in each corner with a crosshair and three status dashes, and a ruler down
--- both edges. All in dp from the nearest edges, so each keeps its size and place in its corner.
local function telemetry(layers: { DrawLayer })
	for corner = 0, 3 do
		local right, low = corner % 2 == 1, corner >= 2
		local function at(x: number, y: number): DrawPoint
			local across, down = 12 + x, 12 + y
			return { x = if right then -across else across, y = if low then -down else down }
		end
		table.insert(
			layers,
			draw.path({
				points = { at(0, 18), at(0, 4), at(4, 0), at(18, 0) },
				unit = "dp",
				alpha = 0.3 * INTENSITY,
				stroke = "thin",
			})
		)
		table.insert(
			layers,
			draw.path({
				points = { at(22, 26), at(30, 26), at(26, 26), at(26, 22), at(26, 30) },
				unit = "dp",
				alpha = 0.3 * INTENSITY,
				stroke = "thin",
			})
		)
		table.insert(
			layers,
			draw.line({
				from = at(24, 0),
				to = at(46, 0),
				unit = "dp",
				dash = "dashed",
				alpha = 0.3 * INTENSITY,
			})
		)
	end
	for _, right in { false, true } do
		local points: { DrawPoint } = {}
		for i = 0, 16 do
			local y = 68 + 48 * i
			local long = if i % 4 == 0 then 10 else 6
			-- Off the right edge, or on the left one.
			local off = if right then FAR else 0
			-- In and out again, then down along the edge to the next.
			table.insert(points, { x = off, y = y })
			table.insert(points, { x = if right then -long else long, y = y })
			table.insert(points, { x = off, y = y })
		end
		table.insert(
			layers,
			draw.path({ points = points, unit = "dp", alpha = 0.16 * INTENSITY, stroke = "hairline" })
		)
	end
end

--- A soft bar of light from the top of the screen to the bottom.
local function beam(layers: { DrawLayer }, knobs: Knobs)
	-- It starts above the screen and ends below. With motion reduced it rests a third of the way
	-- down, where the sweep's phase would leave it.
	local rest = if knobs.still then -0.57 + 1.14 * 0.34 else 0
	local function sweep(): { DrawAnim }
		local scan = draw.anim({ prop = "alpha", source = draw.param(SCAN), from = 0, to = 1 })
		if knobs.still then
			return { scan }
		end
		return {
			draw.anim({ prop = "translate_y", source = draw.time(SWEEP_MS), from = -0.57, to = 0.57, phase = 0.34 }),
			scan,
		}
	end
	table.insert(
		layers,
		draw.gradient({
			stops = {
				{ at = 0.435 + rest, color = "primary", alpha = 0 },
				{ at = 0.5 + rest, color = "primary", alpha = 1 },
				{ at = 0.565 + rest, color = "primary", alpha = 0 },
			},
			angle = 90,
			alpha = 0.06 * INTENSITY,
			anims = sweep(),
		})
	)
	local y = 0.5 + rest
	table.insert(
		layers,
		draw.line({ from = { x = 0.1, y = y }, to = { x = 0.9, y = y }, alpha = 0.1 * INTENSITY, anims = sweep() })
	)
end

--- Neon specks that rise and twinkle, a third of them in the hot colour; still with motion reduced.
local function motes(layers: { DrawLayer }, knobs: Knobs)
	for i, ink in { "primary", "primary", "danger" } :: { DrawColor } do
		local lit = if ink == "danger" then knobs.chroma else 0.4 + 0.6 * knobs.glow
		if lit > 0.01 then
			table.insert(
				layers,
				draw.particles({
					count = 6,
					seed = 70 + i,
					r = 0.8 + 0.2 * i,
					-- dp a second, upwards.
					dy = if knobs.still then 0 else -4.5 - 3.6 * i,
					unit = "dp",
					color = ink,
					alpha = 0.5 * INTENSITY * lit,
					anims = if knobs.still
						then nil
						else {
							draw.anim({
								prop = "alpha",
								source = draw.time(2000 + 900 * i),
								from = 0.35,
								to = 1,
								curve = "sine",
								phase = i / 3,
							}),
						},
				})
			)
		end
	end
end

local function atmosphere(knobs: Knobs): DrawRecipe
	local layers: { DrawLayer } = {
		draw.lines({
			count = MAX_SCANLINES,
			pitch_dp = SCANLINE,
			color = "on_surface",
			alpha = 0.03 * INTENSITY,
			stroke = "hairline",
			anims = with(SCAN, 0),
		}),
	}
	grid(layers)
	telemetry(layers)
	-- Locked on, at two opposite corners: in dp from the nearest edges.
	for _, at in { { x = -15, y = 34 }, { x = 12, y = -37 } } do
		table.insert(
			layers,
			draw.rect({
				x = at.x,
				y = at.y,
				w = 3,
				h = 3,
				unit = "dp",
				color = "danger",
				alpha = 0.35 * INTENSITY,
				anims = with(CHROMA, 0),
			})
		)
	end
	beam(layers, knobs)
	motes(layers, knobs)
	return { layers = layers }
end

return theme({
	id = "cyberpunk",
	title = "Cyberpunk",
	tagline = "Chamfered neon HUD, voltage bars & night-city glow",
	badge = "HUD",
	params = {
		{ key = GLOW, label = "Neon glow", default_value = 0.72, min = 0, max = 1 },
		-- How deep the app cuts the corners of its frames; nothing here follows it.
		{ key = BEVEL, label = "Corner bevel", default_value = 0.65, min = 0, max = 1 },
		{ key = SCAN, label = "HUD scanline", default_value = 0.55, min = 0, max = 1 },
		{ key = CHROMA, label = "Hot accent", default_value = 0.75, min = 0, max = 1 },
	},
	recipe = function(params, env)
		local knobs: Knobs = {
			glow = params[GLOW],
			scan = params[SCAN],
			chroma = params[CHROMA],
			still = env.reduced_motion,
		}
		return {
			-- Neon cyan, #00F0FF.
			seed = { hue = 204.5, chroma = 1 },
			font = "mono",
			motion = "snappy",
			corner_scale = 0,
			shadow_scale = 0.6,
			surfaces = surfaces(knobs),
			-- The city's glow lights a black screen's pixels; the HUD frames carry the look there.
			atmosphere = if env.pure_black then nil else atmosphere(knobs),
		}
	end,
})
