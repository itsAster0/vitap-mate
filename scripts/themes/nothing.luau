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

-- Columns across a 411 dp phone at the pack's 14 dp pitch. Density sets the pitch from it, so a wider
-- screen gets more columns at the same pitch.
local COLUMNS = 28
local PHONE_DP = 411
-- At most this many dots across any surface, which is what a grid costs of a recipe's budget.
local MAX_ACROSS = 80
-- The pack draws its atmosphere at this strength.
local INTENSITY = 0.6
-- There and back, one breath.
local BREATH_MS = 8400

type Knobs = { red: number, glyph: number, pitch: number, still: boolean }

--- Follows the perforation slider while it moves; `rest` is what is left of it at 0.
local function with_dots(rest: number): { DrawAnim }
	return { draw.anim({ prop = "alpha", source = draw.param(DOTS), from = rest, to = 1 }) }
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

--- The matrix punched into a surface, at the pitch of the one behind whatever the surface's size.
local function matrix(ink: DrawColor, alpha: number, knobs: Knobs): DrawLayer
	return draw.dot_grid({
		columns = MAX_ACROSS,
		pitch_dp = knobs.pitch,
		r = 0.7,
		unit = "dp",
		color = ink,
		alpha = alpha,
		anims = with_dots(0),
	})
end

--- A dotted rule under the title, a bracket at each end and the LED in the middle.
local function top_bar(knobs: Knobs): DrawRecipe
	local y = 0.96
	local function rule(from: number, to: number, stroke: "thin" | "medium", alpha: number, rest: number?): DrawLayer
		return draw.line({
			from = { x = from, y = y },
			to = { x = to, y = y },
			stroke = stroke,
			dash = "dotted",
			color = "on_surface",
			alpha = alpha,
			anims = if rest then with_dots(rest) else nil,
		})
	end
	local layers: { DrawLayer } = {
		rule(0.015, 0.024, "medium", 0.55),
		rule(0.976, 0.985, "medium", 0.55),
		-- The LED has the middle to itself.
		rule(0.045, 0.48, "thin", 0.38, 0.26),
		rule(0.52, 0.955, "thin", 0.38, 0.26),
	}
	add(layers, led(0.5, y, 0.03, math.max(knobs.red, 0.35), knobs.glyph * 0.6))
	return { layers = layers }
end

--- A dotted ring with the LED at its top, behind a hero.
local function watermark(knobs: Knobs): DrawRecipe
	local layers: { DrawLayer } = {
		draw.circle({
			x = 0.5,
			y = 0.5,
			r = 0.41,
			stroke = "thin",
			dash = "dotted",
			color = "on_surface",
			alpha = 0.44,
			anims = with_dots(0.27),
		}),
	}
	add(layers, led(0.5, 0.09, 0.04, knobs.red, knobs.glyph))
	return { layers = layers }
end

local function surfaces(knobs: Knobs): { { role: ThemeSurfaceRole, recipe: DrawRecipe } }
	local tile: { DrawLayer } = { matrix("on_primary", 0.12, knobs) }
	add(tile, led(0.91, 0.15, 0.018, knobs.red, knobs.glyph))
	local dialog: { DrawLayer } = { matrix("on_surface", 0.08, knobs) }
	add(dialog, led(0.95, 0.08, 0.01, knobs.red, knobs.glyph))
	return {
		{ role = "card", recipe = { layers = { matrix("on_surface", 0.08, knobs) } } },
		-- Rows stack up, so theirs is lighter.
		{ role = "panel", recipe = { layers = { matrix("on_surface", 0.05, knobs) } } },
		{ role = "tile", recipe = { layers = { matrix("on_surface", 0.08, knobs) } } },
		{ role = "tile_primary", recipe = { layers = tile } },
		{ role = "dialog", recipe = { layers = dialog } },
		{ role = "toast", recipe = { layers = { matrix("on_surface", 0.08, knobs) } } },
		{ role = "nav_bar", recipe = { layers = { matrix("on_surface", 0.08, knobs) } } },
		{ role = "top_bar", recipe = top_bar(knobs) },
		{ role = "watermark", recipe = watermark(knobs) },
	}
end

-- Atmosphere -------------------------------------------------------------------------------------

--- A breath between `low` and full, `phase` of one ahead. Still when there is nothing to breathe, or
--- when the student has motion reduced.
local function breath(low: number, phase: number, knobs: Knobs): { DrawAnim }?
	if low >= 0.995 or knobs.still then
		return nil
	end
	return {
		draw.anim({
			prop = "alpha",
			source = draw.time(BREATH_MS),
			from = low,
			to = 1,
			curve = "sine",
			phase = phase,
		}),
	}
end

--- The matrix over the whole app, with two clusters of LEDs that breathe in turn: an arc against the
--- right edge and a short bar low on the left. It is over the content, so all of it is faint. All in
--- dp, so the clusters keep to the grid's pitch on any screen.
local function atmosphere(knobs: Knobs): DrawRecipe
	local pitch = knobs.pitch
	local low = 1 - 0.55 * knobs.glyph
	local layers: { DrawLayer } = {
		draw.dot_grid({
			columns = MAX_ACROSS,
			pitch_dp = pitch,
			r = 0.7,
			unit = "dp",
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
				r = 1.5,
				unit = "dp",
				color = "on_surface",
				alpha = 0.09 * INTENSITY,
				anims = breath(low, phase, knobs),
			})
		)
	end

	-- A quarter of a ring whose centre is just off the right edge; a negative x counts in from it.
	local arc = 9
	local top = 260
	local tip_x, tip_y = 0, 0
	for i = 0, arc - 1 do
		local angle = math.rad(140 + 80 * i / (arc - 1))
		tip_x = pitch * (1 + 4.5 * math.cos(angle))
		tip_y = top + 4.5 * pitch * math.sin(angle)
		cluster_dot(tip_x, tip_y, 0)
	end
	-- Half a breath behind, so one brightens while the other dims. A negative y counts up from the
	-- bottom edge.
	for i = 0, 4 do
		cluster_dot((i + 0.5) * pitch, -200, 0.5)
	end
	-- Far below the LEDs of the controls, so it never reads as a notification.
	if knobs.red > 0.01 then
		table.insert(
			layers,
			draw.circle({
				x = tip_x,
				y = tip_y,
				r = 2,
				unit = "dp",
				color = "danger",
				alpha = 0.30 * INTENSITY * knobs.red,
				anims = if knobs.glyph > 0.01 then breath(0.5, 0, knobs) else nil,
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
	recipe = function(params, env)
		local knobs: Knobs = {
			red = params[RED],
			glyph = params[GLYPH],
			-- Density is columns across a phone; the pitch keeps them square on any screen.
			pitch = PHONE_DP / math.round(params[DENSITY]),
			still = env.reduced_motion,
		}
		return {
			-- Red's hue with none of its colour: black, white and the greys between.
			seed = { hue = 27, chroma = 0 },
			font = "mono",
			motion = "snappy",
			shadow_scale = 0.6,
			surfaces = surfaces(knobs),
			-- On a black screen every lit dot shows and costs power: the surfaces carry the matrix.
			atmosphere = if env.pure_black then nil else atmosphere(knobs),
		}
	end,
})
