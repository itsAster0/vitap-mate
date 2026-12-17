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

-- The phone the pack's dp are for.
local WIDTH = 411
local HEIGHT = 913
-- A top bar's recipe is drawn over this much of the bar, and the rule is the last 6 dp of it.
local BAR = 64
-- The pack draws its atmosphere at this strength.
local INTENSITY = 0.6
-- Where the flat grid meets the floor, and the point above it that the floor's rays leave.
local HORIZON = 0.7
local VANISHING = 0.62
-- The beam crosses the screen once.
local SWEEP_MS = 16000

type Knobs = { glow: number, scan: number, chroma: number }

--- Follows a slider while it moves; `rest` is what is left of it at 0.
local function with(key: string, rest: number): { DrawAnim }
	return { { prop = "alpha", source = { type = "param", key = key }, from = rest, to = 1 } }
end

-- HUD frames -------------------------------------------------------------------------------------

--- An L along two edges of a surface, `x` by `y` of it long, in the corner at `cx`, `cy`.
local function tick(cx: number, cy: number, x: number, y: number, ink: DrawColor, alpha: number): DrawLayer
	local across = if cx < 0.5 then x else -x
	local down = if cy < 0.5 then y else -y
	return draw.path({
		points = { { x = cx, y = cy + down }, { x = cx, y = cy }, { x = cx + across, y = cy } },
		color = ink,
		alpha = alpha,
		stroke = "bold",
	})
end

--- A lit rim, a sheen from above and a tick in two corners, each `reach` dp long on a surface of
--- `width` by `height` dp.
local function hud(width: number, height: number, reach: number, rim: number, ink: DrawColor, knobs: Knobs): DrawRecipe
	local sheen = 0.07 * (0.4 + 0.6 * knobs.glow)
	local layers: { DrawLayer } = {
		draw.gradient({
			stops = { { at = 0, color = ink, alpha = sheen }, { at = 0.7, color = ink, alpha = 0 } },
			angle = 90,
		}),
		-- The surface clips the outer half of it.
		draw.rect({ x = 0, y = 0, w = 1, h = 1, color = ink, alpha = rim, stroke = "medium" }),
		tick(0, 0, reach / width, reach / height, ink, 0.55 + 0.45 * knobs.glow),
	}
	if knobs.chroma > 0.01 then
		table.insert(layers, tick(1, 1, reach / width, reach / height, "danger", 0.9 * knobs.chroma))
	end
	return { layers = layers }
end

--- A hairline that drops into a bracket foot at each end, with status dashes beside the feet and a
--- diamond in the gap at its middle.
local function top_bar(knobs: Knobs): DrawRecipe
	local function y(dp: number): number
		return 1 - (6 - dp) / BAR
	end
	local foot, top = y(5.5), y(1)
	local run = 4.5 / WIDTH
	local gap = 7 / WIDTH
	local left: { DrawPoint } = { { x = 0, y = foot }, { x = run, y = top }, { x = 0.5 - gap, y = top } }
	local right: { DrawPoint } = { { x = 1, y = foot }, { x = 1 - run, y = top }, { x = 0.5 + gap, y = top } }
	local layers: { DrawLayer } = {}
	for _, points in { left, right } do
		table.insert(layers, draw.path({ points = points, alpha = 0.22 * knobs.glow, stroke = "bold" }))
		table.insert(layers, draw.path({ points = points, alpha = 0.8, stroke = "thin" }))
	end
	local dash = 5 / WIDTH
	for i = 0, 3 do
		local x = run + (6 + 8 * i) / WIDTH
		table.insert(
			layers,
			draw.line({
				from = { x = x, y = y(4.5) },
				to = { x = x + dash, y = y(4.5) },
				alpha = 0.5 * (1 - 0.2 * i),
			})
		)
		if i < 3 then
			table.insert(
				layers,
				draw.line({
					from = { x = 1 - x - dash, y = y(4.5) },
					to = { x = 1 - x, y = y(4.5) },
					color = if i == 0 then "warning" else "primary",
					alpha = if i == 0 then 0.8 else 0.35,
				})
			)
		end
	end
	table.insert(
		layers,
		draw.path({
			points = {
				{ x = 0.5, y = y(0.4) },
				{ x = 0.5 + 2.6 / WIDTH, y = y(3) },
				{ x = 0.5, y = y(5.6) },
				{ x = 0.5 - 2.6 / WIDTH, y = y(3) },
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
		{ role = "card", recipe = hud(380, 120, 14, 0.36, "primary", knobs) },
		-- Rows stack up, so theirs is only a frame.
		{ role = "panel", recipe = row },
		{ role = "chip", recipe = row },
		{ role = "tile", recipe = hud(180, 110, 9, 0.36, "primary", knobs) },
		{ role = "tile_primary", recipe = hud(180, 110, 11, 0.45, "on_primary", knobs) },
		{ role = "dialog", recipe = hud(312, 200, 18, 0.65, "primary", knobs) },
		{ role = "sheet", recipe = hud(411, 400, 18, 0.36, "primary", knobs) },
		{ role = "toast", recipe = hud(380, 64, 10, 0.65, "primary", knobs) },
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

--- A grid every 32 dp down to the horizon, and the floor in perspective below it.
local function grid(layers: { DrawLayer })
	local cell_x, cell_y = 32 / WIDTH, 32 / HEIGHT
	local columns = math.floor(1 / cell_x)
	local rows = math.floor(HORIZON / cell_y)
	local function wire(points: { DrawPoint }, alpha: number)
		table.insert(layers, draw.path({ points = points, alpha = alpha * INTENSITY, stroke = "hairline" }))
	end
	wire(
		weave(columns, function(i)
			return { x = i * cell_x, y = -0.01 }, { x = i * cell_x, y = HORIZON }
		end),
		0.05
	)
	wire(
		weave(rows, function(i)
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
--- both edges.
local function telemetry(layers: { DrawLayer })
	for corner = 0, 3 do
		local right, low = corner % 2 == 1, corner >= 2
		local function at(x: number, y: number): DrawPoint
			local across, down = (12 + x) / WIDTH, (12 + y) / HEIGHT
			return { x = if right then 1 - across else across, y = if low then 1 - down else down }
		end
		table.insert(
			layers,
			draw.path({
				points = { at(0, 18), at(0, 4), at(4, 0), at(18, 0) },
				alpha = 0.3 * INTENSITY,
				stroke = "thin",
			})
		)
		table.insert(
			layers,
			draw.path({
				points = { at(22, 26), at(30, 26), at(26, 26), at(26, 22), at(26, 30) },
				alpha = 0.3 * INTENSITY,
				stroke = "thin",
			})
		)
		for i = 0, 2 do
			table.insert(
				layers,
				draw.line({ from = at(24 + 7 * i, 0), to = at(28 + 7 * i, 0), alpha = 0.3 * INTENSITY })
			)
		end
	end
	for _, edge in { 0, 1 } do
		local points: { DrawPoint } = {}
		local ticks = 16
		for i = 0, ticks do
			local y = 0.075 + 0.85 * i / ticks
			local long = (if i % 4 == 0 then 10 else 6) / WIDTH
			local off = if edge == 0 then -0.01 else 1.01
			-- In and out again, then down past the edge to the next.
			table.insert(points, { x = off, y = y })
			table.insert(points, { x = math.abs(edge - long), y = y })
			table.insert(points, { x = off, y = y })
		end
		table.insert(layers, draw.path({ points = points, alpha = 0.16 * INTENSITY, stroke = "hairline" }))
	end
end

--- A soft bar of light from the top of the screen to the bottom.
local function beam(layers: { DrawLayer })
	-- It starts above the screen and ends below. With motion reduced it rests a third of the way down.
	local function sweep(): { DrawAnim }
		return {
			{
				prop = "translate_y",
				source = { type = "time", period_ms = SWEEP_MS },
				from = -0.57,
				to = 0.57,
				phase = 0.34,
			},
			{ prop = "alpha", source = { type = "param", key = SCAN }, from = 0, to = 1 },
		}
	end
	table.insert(
		layers,
		draw.gradient({
			stops = {
				{ at = 0.435, color = "primary", alpha = 0 },
				{ at = 0.5, color = "primary", alpha = 1 },
				{ at = 0.565, color = "primary", alpha = 0 },
			},
			angle = 90,
			alpha = 0.06 * INTENSITY,
			anims = sweep(),
		})
	)
	table.insert(
		layers,
		draw.line({ from = { x = 0.1, y = 0.5 }, to = { x = 0.9, y = 0.5 }, alpha = 0.1 * INTENSITY, anims = sweep() })
	)
end

--- Neon specks that rise and twinkle, a third of them in the hot colour.
local function motes(layers: { DrawLayer }, knobs: Knobs)
	for i, ink in { "primary", "primary", "danger" } :: { DrawColor } do
		local lit = if ink == "danger" then knobs.chroma else 0.4 + 0.6 * knobs.glow
		if lit > 0.01 then
			table.insert(
				layers,
				draw.particles({
					count = 6,
					seed = 70 + i,
					r = (0.8 + 0.2 * i) / WIDTH,
					dy = -0.005 - 0.004 * i,
					color = ink,
					alpha = 0.5 * INTENSITY * lit,
					anims = {
						{
							prop = "alpha",
							source = { type = "time", period_ms = 2000 + 900 * i },
							from = 0.35,
							to = 1,
							curve = "sine",
							phase = i / 3,
						},
					},
				})
			)
		end
	end
end

local function atmosphere(knobs: Knobs): DrawRecipe
	local layers: { DrawLayer } = {
		draw.lines({
			count = 150,
			color = "on_surface",
			alpha = 0.03 * INTENSITY,
			stroke = "hairline",
			anims = with(SCAN, 0),
		}),
	}
	grid(layers)
	telemetry(layers)
	-- Locked on, at two opposite corners.
	local w, h = 3 / WIDTH, 3 / HEIGHT
	for _, at in { { x = 1 - 15 / WIDTH, y = 34 / HEIGHT }, { x = 12 / WIDTH, y = 1 - 37 / HEIGHT } } do
		table.insert(
			layers,
			draw.rect({
				x = at.x,
				y = at.y,
				w = w,
				h = h,
				color = "danger",
				alpha = 0.35 * INTENSITY,
				anims = with(CHROMA, 0),
			})
		)
	end
	beam(layers)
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
	recipe = function(params)
		local knobs: Knobs = { glow = params[GLOW], scan = params[SCAN], chroma = params[CHROMA] }
		return {
			-- Neon cyan, #00F0FF.
			seed = { hue = 204.5, chroma = 1 },
			font = "mono",
			motion = "snappy",
			corner_scale = 0,
			shadow_scale = 0.6,
			surfaces = surfaces(knobs),
			atmosphere = atmosphere(knobs),
		}
	end,
})
