--!strict
-- Nothing: a dot-matrix in black and white with one red LED. Design: `themes/nothing`.
--
-- The LED is the only colour. It takes `danger`, the theme's red, and not an accent of its own: what
-- is live or selected stays black or white, as on the phone.

-- The same keys as the app's own pack, so where a student left a slider still counts.
local DOTS = "nothing.dots"
local RED = "nothing.red"
local GLYPH = "nothing.glyph"
local DENSITY = "nothing.density"

-- Columns across a phone at the pack's 14 dp pitch. The sizes below are for a screen this wide.
local COLUMNS = 28
local WIDTH = 411
-- A phone's width over its height, so a ring on it comes out round.
local ASPECT = 0.45
-- The pack draws its atmosphere at this strength.
local INTENSITY = 0.6
-- There and back, one breath.
local BREATH_MS = 8400

type Knobs = { red: number, glyph: number, density: number }

--- Follows the perforation slider while it moves; `rest` is what is left of it at 0.
local function with_dots(rest: number): { DrawAnim }
	return { { prop = "alpha", source = { type = "param", key = DOTS }, from = rest, to = 1 } }
end

--- The status LED: a soft halo and its core, which never goes fully dark.
local function led(x: number, y: number, r: number, red: number, glyph: number): { DrawLayer }
	if red <= 0.01 then
		return {}
	end
	return {
		draw.circle({
			x = x,
			y = y,
			r = r * (1.9 + 1.2 * glyph),
			color = "danger",
			alpha = (0.08 + 0.16 * glyph) * red,
		}),
		draw.circle({ x = x, y = y, r = r, color = "danger", alpha = 0.45 + 0.55 * red }),
	}
end

local function add(layers: { DrawLayer }, more: { DrawLayer })
	for _, layer in more do
		table.insert(layers, layer)
	end
end

-- Perforated surfaces ----------------------------------------------------------------------------

--- A surface `width` by `height` dp with the matrix punched into it, at the pitch of the one behind.
local function matrix(width: number, height: number, ink: DrawColor, alpha: number, knobs: Knobs): DrawLayer
	return draw.dot_grid({
		columns = math.max(2, math.round(width / WIDTH * knobs.density)),
		r = 0.7 / math.min(width, height),
		color = ink,
		alpha = alpha,
		anims = with_dots(0),
	})
end

--- A dotted rule under the title, a bracket at each end and the LED in the middle.
local function top_bar(knobs: Knobs): DrawRecipe
	local layers: { DrawLayer } = {}
	local y = 0.96
	for _, x in { 0.015, 0.024, 0.976, 0.985 } do
		table.insert(layers, draw.circle({ x = x, y = y, r = 0.018, color = "on_surface", alpha = 0.55 }))
	end
	local steps = 40
	for i = 0, steps do
		-- The LED has the middle to itself.
		if i ~= steps / 2 then
			table.insert(
				layers,
				draw.circle({
					x = 0.045 + 0.91 * i / steps,
					y = y,
					r = 0.011,
					color = "on_surface",
					alpha = 0.38,
					anims = with_dots(0.26),
				})
			)
		end
	end
	add(layers, led(0.5, y, 0.03, math.max(knobs.red, 0.35), knobs.glyph * 0.6))
	return { layers = layers }
end

--- A dotted ring with the LED at its top, behind a hero.
local function watermark(knobs: Knobs): DrawRecipe
	local layers: { DrawLayer } = {}
	local count = 40
	for i = 1, count do
		local angle = 2 * math.pi * i / count
		table.insert(
			layers,
			draw.circle({
				x = 0.5 + 0.41 * math.cos(angle),
				y = 0.5 + 0.41 * math.sin(angle),
				r = 0.011,
				color = "on_surface",
				alpha = 0.44,
				anims = with_dots(0.27),
			})
		)
	end
	add(layers, led(0.5, 0.09, 0.04, knobs.red, knobs.glyph))
	return { layers = layers }
end

local function surfaces(knobs: Knobs): { { role: ThemeSurfaceRole, recipe: DrawRecipe } }
	local tile: { DrawLayer } = { matrix(180, 110, "on_primary", 0.12, knobs) }
	add(tile, led(0.91, 0.15, 0.018, knobs.red, knobs.glyph))
	local dialog: { DrawLayer } = { matrix(312, 200, "on_surface", 0.08, knobs) }
	add(dialog, led(0.95, 0.08, 0.01, knobs.red, knobs.glyph))
	return {
		{ role = "card", recipe = { layers = { matrix(380, 120, "on_surface", 0.08, knobs) } } },
		-- Rows stack up, so theirs is lighter.
		{ role = "panel", recipe = { layers = { matrix(380, 64, "on_surface", 0.05, knobs) } } },
		{ role = "tile", recipe = { layers = { matrix(180, 110, "on_surface", 0.08, knobs) } } },
		{ role = "tile_primary", recipe = { layers = tile } },
		{ role = "dialog", recipe = { layers = dialog } },
		{ role = "toast", recipe = { layers = { matrix(380, 64, "on_surface", 0.08, knobs) } } },
		{ role = "nav_bar", recipe = { layers = { matrix(388, 64, "on_surface", 0.08, knobs) } } },
		{ role = "top_bar", recipe = top_bar(knobs) },
		{ role = "watermark", recipe = watermark(knobs) },
	}
end

-- Atmosphere -------------------------------------------------------------------------------------

--- A breath between `low` and full, `phase` of one ahead. Still when there is nothing to breathe.
local function breath(low: number, phase: number): { DrawAnim }?
	if low >= 0.995 then
		return nil
	end
	return {
		{
			prop = "alpha",
			source = { type = "time", period_ms = BREATH_MS },
			from = low,
			to = 1,
			curve = "sine",
			phase = phase,
		},
	}
end

--- The matrix over the whole app, with two clusters of LEDs that breathe in turn: an arc against the
--- right edge and a short bar low on the left. It is over the content, so all of it is faint.
local function atmosphere(knobs: Knobs): DrawRecipe
	local pitch = 1 / knobs.density
	local low = 1 - 0.55 * knobs.glyph
	local layers: { DrawLayer } = {
		draw.dot_grid({
			columns = knobs.density,
			r = 0.7 / WIDTH,
			color = "on_surface",
			alpha = 0.065 * INTENSITY,
		}),
	}
	local function cluster_dot(x: number, y: number, phase: number)
		table.insert(
			layers,
			draw.circle({
				x = x,
				y = y,
				r = 1.5 / WIDTH,
				color = "on_surface",
				alpha = 0.09 * INTENSITY,
				anims = breath(low, phase),
			})
		)
	end

	-- A quarter of a ring whose centre is just off the screen.
	local arc = 9
	local tip_x, tip_y = 0, 0
	for i = 0, arc - 1 do
		local angle = math.rad(140 + 80 * i / (arc - 1))
		tip_x = 1 + pitch + 4.5 * pitch * math.cos(angle)
		tip_y = 0.30 + 4.5 * pitch * ASPECT * math.sin(angle)
		cluster_dot(tip_x, tip_y, 0)
	end
	-- Half a breath behind, so one brightens while the other dims.
	for i = 0, 4 do
		cluster_dot((i + 0.5) * pitch, 0.78, 0.5)
	end
	-- Far below the LEDs of the controls, so it never reads as a notification.
	if knobs.red > 0.01 then
		table.insert(
			layers,
			draw.circle({
				x = tip_x,
				y = tip_y,
				r = 2 / WIDTH,
				color = "danger",
				alpha = 0.30 * INTENSITY * knobs.red,
				anims = if knobs.glyph > 0.01 then breath(0.5, 0) else nil,
			})
		)
	end
	return { layers = layers }
end

return theme({
	id = "nothing",
	title = "Nothing",
	tagline = "Dot-matrix monochrome with a single red LED",
	badge = "Dot",
	params = {
		{ key = DOTS, label = "Perforation", default_value = 0.70, min = 0, max = 1 },
		{ key = RED, label = "Red LED accent", default_value = 0.85, min = 0, max = 1 },
		{ key = GLYPH, label = "Glyph pulse", default_value = 0.50, min = 0, max = 1 },
		{ key = DENSITY, label = "Dot density", default_value = COLUMNS, min = 20, max = 40 },
	},
	recipe = function(params)
		local knobs: Knobs = {
			red = params[RED],
			glyph = params[GLYPH],
			-- A grid takes whole columns.
			density = math.round(params[DENSITY]),
		}
		return {
			-- Red's hue with none of its colour: black, white and the greys between.
			seed = { hue = 27, chroma = 0 },
			font = "mono",
			motion = "snappy",
			shadow_scale = 0.6,
			surfaces = surfaces(knobs),
			atmosphere = atmosphere(knobs),
		}
	end,
})
