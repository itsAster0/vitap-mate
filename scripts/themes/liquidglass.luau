--!strict
-- Liquid Glass: clear lenses with a glossy rim over an aurora that drifts behind them. Design:
-- `themes/liquidglass`.
--
-- The app's own controls and nav bar still bend what is behind them; these surfaces only light the
-- glass. There is no white to draw with, so the rim's highlight is `on_surface`, faint by day.

-- The same keys as the app's own pack, so where a student left a slider still counts.
local BLUR = "glass.blur"
local REFRACTION = "glass.refraction"
local DISPERSION = "glass.dispersion"
local TINT = "glass.tint"
local RIM = "glass.rim"

-- A top bar's recipe is drawn over this much of the bar, and the rule is the last 6 dp of it.
local BAR = 64
-- The pack draws its atmosphere at this strength.
local INTENSITY = 0.45
-- Once round for both glows.
local DRIFT_MS = 14000
-- A gradient fills its canvas; at this scale a glow can sit anywhere on the screen and still fade
-- out before the edge of its own.
local SPREAD = 2.6

type Knobs = { refraction: number, dispersion: number, tint: number, rim: number }

-- Glass surfaces ---------------------------------------------------------------------------------

--- Light through glass: a tint from the top left, colour split toward the bottom right, a rim and
--- the specular line along the top. `ink` is what lights it: the fill's own on a primary tile.
local function lens(ink: DrawColor, depth: number, knobs: Knobs): DrawRecipe
	local layers: { DrawLayer } = {
		draw.gradient({
			stops = {
				{ at = 0, color = ink, alpha = 0.10 + 0.14 * knobs.tint },
				{ at = 0.45, color = ink, alpha = 0 },
				{ at = 1, color = "lab", alpha = 0.10 * knobs.dispersion },
			},
			angle = 30,
			alpha = depth,
		}),
		draw.rect({ x = 0, y = 0, w = 1, h = 1, color = ink, alpha = 0.22 * knobs.rim * depth, stroke = "medium" }),
	}
	if knobs.rim > 0.01 then
		table.insert(
			layers,
			draw.line({
				from = { x = 0.08, y = 0 },
				to = { x = 0.62, y = 0 },
				color = if ink == "primary" then "on_surface" else ink,
				alpha = 0.22 * knobs.rim * depth,
				stroke = "medium",
			})
		)
	end
	return { layers = layers }
end

--- A hairline brightest just left of the middle, over a faint shadow that gives the slab its depth.
local function top_bar(knobs: Knobs): DrawRecipe
	local y = 1 - 1 / BAR
	local layers: { DrawLayer } = {
		draw.line({
			from = { x = 0.04, y = 1 },
			to = { x = 0.96, y = 1 },
			color = "shadow",
			alpha = 1,
			stroke = "hairline",
		}),
	}
	-- Three overlapping lengths, so it fades out at both ends.
	for _, span in { { 0.14, 0.86, 0.25 }, { 0.26, 0.74, 0.3 }, { 0.32, 0.56, 0.45 } } do
		table.insert(
			layers,
			draw.line({
				from = { x = span[1], y = y },
				to = { x = span[2], y = y },
				color = "on_surface",
				alpha = span[3] * knobs.rim,
				stroke = "hairline",
			})
		)
	end
	return { layers = layers }
end

local function surfaces(knobs: Knobs): { { role: ThemeSurfaceRole, recipe: DrawRecipe } }
	return {
		{ role = "card", recipe = lens("primary", 1, knobs) },
		-- Rows stay plain, so lists read cleanly.
		{ role = "panel", recipe = lens("primary", 0.4, knobs) },
		{ role = "tile", recipe = lens("primary", 1, knobs) },
		{ role = "tile_primary", recipe = lens("on_primary", 1, knobs) },
		{ role = "chip", recipe = lens("primary", 1.15, knobs) },
		{ role = "dialog", recipe = lens("primary", 0.8, knobs) },
		{ role = "sheet", recipe = lens("primary", 0.8, knobs) },
		{ role = "toast", recipe = lens("primary", 1.15, knobs) },
		{ role = "input", recipe = lens("primary", 0.55, knobs) },
		{ role = "top_bar", recipe = top_bar(knobs) },
	}
end

-- Atmosphere -------------------------------------------------------------------------------------

--- A soft glow of `ink`, `size` screen widths across, that swings round its place once a drift.
local function glow(
	ink: DrawColor,
	alpha: number,
	size: number,
	x: number,
	y: number,
	swing: number,
	phase: number
): DrawLayer
	-- The canvas, scaled up by SPREAD about its centre, is this many screens from side to side.
	local edge = size / (SPREAD * math.sqrt(1 + (1 / 0.45) ^ 2) / 2)
	local function at(): DrawAnim
		return { prop = "scale", source = { type = "time", period_ms = DRIFT_MS }, from = SPREAD, to = SPREAD }
	end
	return draw.gradient({
		stops = {
			{ at = 0, color = ink, alpha = 1 },
			{ at = edge * 0.5, color = ink, alpha = 0.35 },
			{ at = edge, color = ink, alpha = 0 },
		},
		radial = true,
		alpha = alpha * INTENSITY,
		anims = {
			at(),
			{
				prop = "translate_x",
				source = { type = "time", period_ms = DRIFT_MS },
				from = x - swing - 0.5,
				to = x + swing - 0.5,
				curve = "sine",
				phase = phase,
			},
			{ prop = "translate_y", source = { type = "time", period_ms = DRIFT_MS }, from = y - 0.5, to = y - 0.5 },
		},
	})
end

--- The aurora behind the glass: the primary's glow high on the left and the lab colour's on the
--- right, crossing slowly, with a third that splits off as the colour disperses.
local function atmosphere(knobs: Knobs): DrawRecipe
	local layers: { DrawLayer } = {
		glow("primary", 0.18, 0.65, 0.25, 0.08, 0.18, 0),
		glow("lab", 0.15, 0.55, 0.78, 0.14, 0.14, 0.25),
	}
	if knobs.dispersion > 0.01 then
		table.insert(layers, glow("accent", 0.08 * knobs.dispersion, 0.4, 0.5, 0.9, 0.22 * knobs.refraction, 0.6))
	end
	return { layers = layers }
end

return theme({
	id = "liquidglass",
	title = "Liquid Glass",
	tagline = "Refracting lenses, spring swell & glossy rims",
	badge = "Lab",
	params = {
		-- How much the app's own glass blurs what is behind it; nothing here follows it.
		{ key = BLUR, label = "Glass blur", default_value = 0.55, min = 0, max = 1 },
		{ key = REFRACTION, label = "Lens refraction", default_value = 0.65, min = 0, max = 1 },
		{ key = DISPERSION, label = "Chromatic dispersion", default_value = 0.45, min = 0, max = 1 },
		{ key = TINT, label = "Frost tint", default_value = 0.28, min = 0, max = 1 },
		{ key = RIM, label = "Specular rim", default_value = 0.75, min = 0, max = 1 },
	},
	recipe = function(params)
		local knobs: Knobs = {
			refraction = params[REFRACTION],
			dispersion = params[DISPERSION],
			tint = params[TINT],
			rim = params[RIM],
		}
		return {
			-- Crystal blue, #0070DC.
			seed = { hue = 263, chroma = 1 },
			motion = "fluid",
			corner_scale = 1.1,
			surfaces = surfaces(knobs),
			atmosphere = atmosphere(knobs),
		}
	end,
})
