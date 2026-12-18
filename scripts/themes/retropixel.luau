--!strict
-- Retro Pixel: stepped frames, hard bevels and a cartridge label's grain. Design: `themes/retropixel`.
--
-- Everything sits on whole dp and in straight lines, so nothing here moves: a still screen is the
-- look, and costs no frames.

-- The same keys as the app's own pack, so where a student left a slider still counts.
local NOTCH = "retro.notch"
local SHADOW = "retro.shadow"
local BEVEL = "retro.bevel"

-- A top bar's recipe is drawn over this much of the bar.
local BAR = 64
-- Past the far edge of any surface, which clips what reaches beyond it.
local FAR = 4096
-- The pack draws its atmosphere at this strength.
local INTENSITY = 0.5
-- The halftone's pitch and a CRT line's, in dp, and at most how many of each fit on a screen.
local CELL = 12
local SCANLINE = 6
local MAX_CELLS = 80
local MAX_SCANLINES = 240

type Knobs = { shadow: number, bevel: number }

--- Follows a slider while it moves; `rest` is what is left of it at 0.
local function with(key: string, rest: number): { DrawAnim }
	return { draw.anim({ prop = "alpha", source = draw.param(key), from = rest, to = 1 }) }
end

-- Pixel frames -----------------------------------------------------------------------------------

--- A frame for a surface: an ink border, a lit top and left edge, a shaded bottom and right one,
--- and, `depth` dp deep, the hard shadow that the app's own frame casts outside it, here inside
--- along the same two edges. In dp, so the edges keep their width on a surface of any size; a
--- negative `x` or `y` counts in from the right or bottom edge.
local function frame(depth: number, ink: DrawColor, light: DrawColor, knobs: Knobs): DrawRecipe
	local layers: { DrawLayer } = {}
	local cast = depth * knobs.shadow
	if cast > 0.2 then
		table.insert(
			layers,
			draw.rect({ x = -cast, y = 0, w = cast, h = FAR, unit = "dp", color = "on_surface", alpha = 0.12 })
		)
		table.insert(
			layers,
			draw.rect({ x = 0, y = -cast, w = FAR, h = cast, unit = "dp", color = "on_surface", alpha = 0.12 })
		)
	end
	if knobs.bevel > 0.01 then
		table.insert(
			layers,
			draw.path({
				points = { { x = 3, y = -4 }, { x = 3, y = 3 }, { x = -4, y = 3 } },
				unit = "dp",
				color = light,
				alpha = 0.5 * knobs.bevel,
				stroke = "medium",
				anims = with(BEVEL, 0),
			})
		)
		table.insert(
			layers,
			draw.path({
				points = { { x = 4, y = -3 }, { x = -3, y = -3 }, { x = -3, y = 4 } },
				unit = "dp",
				color = "on_surface",
				alpha = 0.18 * knobs.bevel,
				stroke = "medium",
				anims = with(BEVEL, 0),
			})
		)
	end
	-- The surface clips the outer half of it, which leaves a 2 dp line.
	table.insert(layers, draw.rect({ x = 0, y = 0, w = 1, h = 1, color = ink, alpha = 0.9, stroke = "bold" }))
	return { layers = layers }
end

--- A 2 dp ink ledge under the title, its shadow stepping in a run from the ends, accent and ink ticks
--- at both ends and a dithered dash in the middle.
local function ledge(): DrawRecipe
	local cell = 2
	local layers: { DrawLayer } = {
		draw.rect({ x = 0, y = -2 * cell, w = FAR, h = cell, unit = "dp", color = "outline" }),
		-- The ticks at the right end cover the last of it.
		draw.rect({ x = 3 * cell, y = -cell, w = FAR, h = cell, unit = "dp", color = "on_surface", alpha = 0.2 }),
	}
	for i = 0, 2 do
		local ink: DrawColor = if i % 2 == 0 then "primary" else "outline"
		for _, x in { i * cell, -(i + 1) * cell } do
			table.insert(layers, draw.rect({ x = x, y = -cell, w = cell, h = cell, unit = "dp", color = ink }))
		end
	end
	-- Centred on the bar, so on its canvas: one dashed line in place of a cell each.
	local y = 1 - cell / 2 / BAR
	table.insert(
		layers,
		draw.line({
			from = { x = 0.473, y = y },
			to = { x = 0.527, y = y },
			stroke = "medium",
			dash = "dashed",
			alpha = 0.6,
		})
	)
	return { layers = layers }
end

local function surfaces(knobs: Knobs): { { role: ThemeSurfaceRole, recipe: DrawRecipe } }
	return {
		{ role = "card", recipe = frame(4, "outline", "card", knobs) },
		{ role = "panel", recipe = frame(2.8, "outline", "card", knobs) },
		{ role = "tile", recipe = frame(4, "outline", "card", knobs) },
		{ role = "tile_primary", recipe = frame(4, "outline", "on_primary", knobs) },
		{ role = "chip", recipe = frame(2.5, "outline", "card", knobs) },
		{ role = "dialog", recipe = frame(5.2, "outline", "card", knobs) },
		{ role = "sheet", recipe = frame(5.2, "outline", "card", knobs) },
		{ role = "toast", recipe = frame(5.2, "outline", "card", knobs) },
		{ role = "input", recipe = frame(1.8, "outline", "card", knobs) },
		{ role = "top_bar", recipe = ledge() },
	}
end

-- Atmosphere -------------------------------------------------------------------------------------

--- Cartridge-paper grain: 1 dp CRT lines every 6 dp, a halftone of 1 dp dots every 12 dp and, on a
--- lattice twice as wide, double-size dots in the accent. All at a dp pitch, so a bigger screen gets
--- more of them and not bigger ones.
local function atmosphere(): DrawRecipe
	return {
		layers = {
			draw.lines({
				count = MAX_SCANLINES,
				pitch_dp = SCANLINE,
				color = "on_surface",
				alpha = 0.05 * INTENSITY,
				stroke = "thin",
			}),
			draw.dot_grid({
				columns = MAX_CELLS,
				pitch_dp = CELL,
				r = 0.5,
				unit = "dp",
				color = "on_surface",
				alpha = 0.08 * INTENSITY,
			}),
			draw.dot_grid({
				columns = MAX_CELLS // 2,
				pitch_dp = CELL * 2,
				r = 1,
				unit = "dp",
				color = "primary",
				alpha = 0.11 * INTENSITY,
			}),
		},
	}
end

return theme({
	id = "retropixel",
	title = "Retro Pixel",
	tagline = "Stepped pixel frames, bevels & 16-bit charm",
	badge = "8-Bit",
	params = {
		-- How far the app steps in the corners of its frames; nothing here follows it.
		{ key = NOTCH, label = "Pixel corner step", default_value = 0.5, min = 0, max = 1 },
		{ key = SHADOW, label = "Hard shadow offset", default_value = 0.6, min = 0, max = 1 },
		{ key = BEVEL, label = "Inner bevel strength", default_value = 0.7, min = 0, max = 1 },
	},
	recipe = function(params, env)
		local knobs: Knobs = { shadow = params[SHADOW], bevel = params[BEVEL] }
		return {
			-- Cartridge blue, #3B5DC9.
			seed = { hue = 274.4, chroma = 0.57 },
			font = "mono",
			motion = "snappy",
			corner_scale = 0,
			border_scale = 1.25,
			shadow_scale = 1.2,
			surfaces = surfaces(knobs),
			-- The grain lights a black screen's pixels; the frames carry the look there.
			atmosphere = if env.pure_black then nil else atmosphere(),
		}
	end,
})
