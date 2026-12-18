--!strict
-- Holiday: evergreen and snow for Christmas, champagne gold for New Year. Design: `themes/holiday`.
--
-- Gold is `warning` and holly red is `danger`; snow is `muted`, which stays readable on cream by day
-- and on pine by night.

-- The same keys as the app's own pack, so where a student left a slider still counts.
local SNOW = "holiday.snow"
local WIND = "holiday.wind"
local SPARKLE = "holiday.sparkle"
local FROST = "holiday.frost"
local GOLD = "holiday.gold"

-- A top bar's recipe is drawn over this much of the bar, and the rule is the last 6 dp of it.
local BAR = 64
-- shortcut: the garland centres on the bar, so it is drawn on the bar's canvas and its star is made
-- round for a phone's bar, this many times as wide as it is high; draw it in dp once a layer can
-- be placed from the centre.
local BAR_ASPECT = 411 / BAR
-- The pack draws its atmosphere at this strength.
local INTENSITY = 0.72
-- At full sliders: far and mid flakes, near crystals and gold stars.
local FLAKES, CRYSTALS, STARS = 64, 8, 18

type Knobs = { snow: number, wind: number, sparkle: number, frost: number, gold: number, still: boolean }

--- Follows a slider while it moves; `rest` is what is left of it at 0.
local function with(key: string, rest: number): { DrawAnim }
	return { draw.anim({ prop = "alpha", source = draw.param(key), from = rest, to = 1 }) }
end

--- A number from 0 to 1 for the `i`th of something, the same on every phone and every start.
local function hash(i: number, a: number, b: number, m: number): number
	return ((i * a + b) % m) / m
end

--- A four-point star with a narrow waist, `arm` across `x` and `y` of a canvas `aspect` wide.
local function star(x: number, y: number, arm: number, aspect: number): { DrawPoint }
	local waist = arm * 0.19
	local points: { DrawPoint } = {}
	for k = 0, 7 do
		local angle = math.pi / 4 * k - math.pi / 2
		local r = if k % 2 == 0 then arm else waist
		table.insert(points, { x = x + r * math.cos(angle), y = y + r * math.sin(angle) * aspect })
	end
	return points
end

--- A place on the screen in dp for the `i`th of something: `x` in from the left edge for even `i`
--- and the right for odd, so both edges get some on a screen of any width, and `y` likewise from the
--- top or bottom.
local function scatter(i: number, h1: number, h2: number): (number, number)
	local x = 16 + 180 * h1
	local y = 32 + 380 * h2
	return if i % 2 == 0 then x else -x, if (i // 2) % 2 == 0 then y else -y
end

-- Frosted surfaces -------------------------------------------------------------------------------

--- Frost `cap` dp deep along the top, a gold-touched rim and a glint of gold on the top edge.
local function frosted(cap: number, frost: number, gold: number, knobs: Knobs): DrawRecipe
	local layers: { DrawLayer } = {
		-- Shallow, so the text under it stays crisp.
		draw.gradient({
			stops = { { at = 0, color = "muted", alpha = 0.32 }, { at = 1, color = "muted", alpha = 0 } },
			from = { x = 0, y = 0 },
			to = { x = 0, y = cap },
			unit = "dp",
			alpha = frost * knobs.frost,
		}),
		draw.rect({
			x = 0,
			y = 0,
			w = 1,
			h = 1,
			color = "warning",
			alpha = 0.55 * gold * knobs.gold,
			stroke = "medium",
		}),
	}
	if knobs.gold > 0.01 then
		table.insert(
			layers,
			draw.line({
				from = { x = 0.2, y = 0 },
				to = { x = 0.8, y = 0 },
				color = "warning",
				alpha = 0.5 * gold * knobs.gold,
				stroke = "medium",
			})
		)
	end
	return { layers = layers }
end

--- A gold rule fading out from a star in the middle, with holly berries and pine needles beside it.
local function garland(knobs: Knobs): DrawRecipe
	local y = 1 - 3 / BAR
	local strength = 0.35 + 0.65 * knobs.gold
	-- Of the bar's width: the rule's ends and the gap it leaves the star.
	local inset, gap = 0.049, 0.046
	local layers: { DrawLayer } = {}
	-- Three overlapping lengths, so the rule is brightest by the star.
	for i = 0, 2 do
		local from = inset + (0.5 - gap - inset) * i / 3
		for _, side in { -1, 1 } do
			table.insert(
				layers,
				draw.line({
					from = { x = 0.5 + side * (0.5 - from), y = y },
					to = { x = 0.5 + side * gap, y = y },
					color = "warning",
					alpha = 0.2 * strength,
				})
			)
		end
	end
	for _, side in { -1, 1 } do
		table.insert(layers, draw.circle({ x = 0.5 + side * 0.022, y = y, r = 1.3 / BAR, color = "danger", alpha = 0.8 }))
		table.insert(layers, draw.circle({ x = 0.5 + side * 0.034, y = y, r = 1.05 / BAR, alpha = 0.75 }))
	end
	table.insert(layers, draw.circle({ x = 0.5, y = y, r = 3.75 / BAR, color = "warning", alpha = 0.17 * knobs.gold }))
	table.insert(
		layers,
		draw.path({
			points = star(0.5, y, 3 / BAR / BAR_ASPECT, BAR_ASPECT),
			closed = true,
			color = "warning",
			alpha = 0.95 * strength,
		})
	)
	return { layers = layers }
end

local function surfaces(knobs: Knobs): { { role: ThemeSurfaceRole, recipe: DrawRecipe } }
	return {
		{ role = "card", recipe = frosted(26, 1, 1, knobs) },
		{ role = "panel", recipe = frosted(14, 1, 0.8, knobs) },
		{ role = "tile", recipe = frosted(24, 0.78, 0.8, knobs) },
		{ role = "tile_primary", recipe = frosted(24, 0.78, 0.8, knobs) },
		{ role = "chip", recipe = frosted(10, 0.55, 0.72, knobs) },
		{ role = "dialog", recipe = frosted(34, 1, 1, knobs) },
		{ role = "sheet", recipe = frosted(34, 1, 1, knobs) },
		{ role = "toast", recipe = frosted(14, 0.78, 1, knobs) },
		{ role = "input", recipe = frosted(12, 0.35, 0.42, knobs) },
		{ role = "top_bar", recipe = garland(knobs) },
	}
end

-- Atmosphere -------------------------------------------------------------------------------------

--- Snow in three depths: far and mid flakes drift as dots, and near ones are six-armed crystals that
--- turn and sway as they fall. Flakes keep their size and speed in dp on any screen.
local function snow(layers: { DrawLayer }, knobs: Knobs)
	local wind = if knobs.still then 0 else (0.25 + 1.35 * knobs.wind) * 14
	local count = math.round(FLAKES * knobs.snow)
	local depths = {
		{ share = 0.7, r = 1.3, fall = 38, drift = wind * 0.5, alpha = 0.3 },
		{ share = 0.3, r = 2.2, fall = 67, drift = wind, alpha = 0.48 },
	}
	for i, depth in depths do
		local n = math.round(count * depth.share)
		if n > 0 then
			table.insert(
				layers,
				draw.particles({
					count = n,
					seed = 20 + i,
					r = depth.r,
					dx = depth.drift,
					dy = if knobs.still then 0 else depth.fall,
					unit = "dp",
					color = "muted",
					alpha = depth.alpha * INTENSITY,
				})
			)
		end
	end
	-- Still, a crystal is only a mark at the top of the screen.
	if knobs.still then
		return
	end
	for i = 0, math.round(CRYSTALS * knobs.snow) - 1 do
		local arm = 4.6 + 2.4 * hash(i, 59, 13, 89)
		local x = 16 + 180 * hash(i, 73, 19, 101)
		x = if i % 2 == 0 then x else -x
		local points: { DrawPoint } = {}
		-- Each arm and back through the middle, so the crystal is one stroke. It starts just under
		-- the top edge and falls in canvases, past the bottom.
		for k = 0, 2 do
			local angle = math.pi / 3 * k
			local dx, dy = arm * math.cos(angle), arm * math.sin(angle)
			table.insert(points, { x = x - dx, y = arm - dy })
			table.insert(points, { x = x + dx, y = arm + dy })
		end
		local fall = math.round(1000 / (0.095 + 0.045 * hash(i, 41, 29, 97)))
		local phase = hash(i, 41, 29, 97)
		table.insert(
			layers,
			draw.path({
				points = points,
				unit = "dp",
				color = "muted",
				alpha = 0.72 * INTENSITY,
				stroke = "thin",
				anims = {
					draw.anim({ prop = "translate_y", source = draw.time(fall), from = -0.02, to = 1.02, phase = phase }),
					draw.anim({
						prop = "translate_x",
						source = draw.time(5200 + 1600 * i),
						from = -knobs.wind * 0.07,
						to = knobs.wind * 0.07,
						curve = "sine",
						phase = phase,
					}),
					-- A crystal looks the same a sixth of a turn on.
					draw.anim({ prop = "rotate", source = draw.time(9000 + 1300 * i), from = 0, to = 60 }),
				},
			})
		)
	end
end

--- Champagne-gold stars that grow and glimmer in turn; the largest throw long, faint rays.
local function sparkles(layers: { DrawLayer }, knobs: Knobs)
	local lit = (0.45 + 0.55 * knobs.gold) * INTENSITY
	for i = 0, math.round(STARS * knobs.sparkle) - 1 do
		local x, y = scatter(i, hash(i, 67, 23, 97), hash(i, 53, 11, 89))
		local arm = 3.6 + 3.4 * hash(i, 37, 17, 83)
		local twinkle = math.round(1000 / (0.34 + 0.52 * hash(i, 37, 17, 83)))
		local phase = hash(i, 67, 23, 97)
		local glimmer: { DrawAnim }? = if knobs.still
			then nil
			else {
				draw.anim({
					prop = "alpha",
					source = draw.time(twinkle),
					from = 0.22,
					to = 1,
					curve = "sine",
					phase = phase,
				}),
				draw.anim({
					prop = "scale",
					source = draw.time(twinkle),
					from = 0.72,
					to = 1.08,
					curve = "sine",
					phase = phase,
				}),
			}
		table.insert(
			layers,
			draw.path({
				points = star(x, y, arm, 1),
				closed = true,
				unit = "dp",
				color = "warning",
				alpha = 0.6 * lit,
				anims = glimmer,
			})
		)
		if arm > 5.6 then
			local ray = arm * 1.75
			table.insert(
				layers,
				draw.path({
					points = {
						{ x = x - ray, y = y },
						{ x = x + ray, y = y },
						{ x = x, y = y },
						{ x = x, y = y - ray },
						{ x = x, y = y + ray },
					},
					unit = "dp",
					color = "warning",
					alpha = 0.2 * lit,
					stroke = "hairline",
					anims = glimmer,
				})
			)
		end
	end
end

local function atmosphere(knobs: Knobs): DrawRecipe
	local layers: { DrawLayer } = {
		-- A cold glow along the top of the screen, 76 dp deep.
		draw.gradient({
			stops = {
				{ at = 0, color = "muted", alpha = 1 },
				{ at = 0.36, color = "muted", alpha = 0.35 },
				{ at = 1, color = "muted", alpha = 0 },
			},
			from = { x = 0, y = 0 },
			to = { x = 0, y = 76 },
			unit = "dp",
			alpha = 0.14 * INTENSITY,
			anims = with(FROST, 0.45),
		}),
	}
	snow(layers, knobs)
	sparkles(layers, knobs)
	return { layers = layers }
end

return theme({
	id = "holiday",
	title = "Holiday",
	tagline = "Christmas snow, evergreen & New Year gold",
	badge = "Xmas & NY",
	params = {
		{ key = SNOW, label = "Snow amount", default_value = 0.65, min = 0, max = 1 },
		{ key = WIND, label = "Wind sway", default_value = 0.45, min = 0, max = 1 },
		{ key = SPARKLE, label = "New Year sparkle", default_value = 0.6, min = 0, max = 1 },
		{ key = FROST, label = "Frost edge sheen", default_value = 0.65, min = 0, max = 1 },
		{ key = GOLD, label = "Warm gold rim", default_value = 0.75, min = 0, max = 1 },
	},
	recipe = function(params, env)
		local knobs: Knobs = {
			snow = params[SNOW],
			wind = params[WIND],
			sparkle = params[SPARKLE],
			frost = params[FROST],
			gold = params[GOLD],
			still = env.reduced_motion,
		}
		return {
			-- Evergreen, #165B33.
			seed = { hue = 155.5, chroma = 0.61 },
			motion = "gentle",
			corner_scale = 1.05,
			border_scale = 1.1,
			surfaces = surfaces(knobs),
			-- Snow over black lights pixels that were off; the frost and gold stay on the surfaces.
			atmosphere = if env.pure_black then nil else atmosphere(knobs),
		}
	end,
})
