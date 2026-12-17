--!strict
-- Retro Pixel: stepped frames, hard bevels and a cartridge label's grain. Design: `themes/retropixel`.
--
-- Everything sits on whole dp and in straight lines, so nothing here moves: a still screen is the
-- look, and costs no frames.

-- The same keys as the app's own pack, so where a student left a slider still counts.
local NOTCH = "retro.notch"
local SHADOW = "retro.shadow"
local BEVEL = "retro.bevel"

-- The phone the pack's dp are for.
local WIDTH = 411
-- A top bar's recipe is drawn over this much of the bar, and the rule is the last 4 dp of it.
local BAR = 64
-- The pack draws its atmosphere at this strength.
local INTENSITY = 0.5
-- The halftone's pitch, and a CRT line every so many dp down a phone 913 dp tall.
local CELL = 12
local SCANLINES = 152

type Knobs = { shadow: number, bevel: number }

--- Follows a slider while it moves; `rest` is what is left of it at 0.
local function with(key: string, rest: number): { DrawAnim }
	return { { prop = "alpha", source = { type = "param", key = key }, from = rest, to = 1 } }
end

-- Pixel frames -----------------------------------------------------------------------------------

--- A frame for a surface `width` by `height` dp: an ink border, a lit top and left edge, a shaded
--- bottom and right one, and, `depth` dp deep, the hard shadow that the app's own frame casts
--- outside it, here inside along the same two edges.
local function frame(
	width: number,
	height: number,
	depth: number,
	ink: DrawColor,
	light: DrawColor,
	knobs: Knobs
): DrawRecipe
	local u, v = 1 / width, 1 / height
	local layers: { DrawLayer } = {}
	local cast = depth * knobs.shadow
	if cast > 0.2 then
		table.insert(
			layers,
			draw.rect({ x = 1 - cast * u, y = 0, w = cast * u, h = 1, color = "on_surface", alpha = 0.12 })
		)
		table.insert(
			layers,
			draw.rect({ x = 0, y = 1 - cast * v, w = 1, h = cast * v, color = "on_surface", alpha = 0.12 })
		)
	end
	if knobs.bevel > 0.01 then
		table.insert(
			layers,
			draw.path({
				points = { { x = 3 * u, y = 1 - 4 * v }, { x = 3 * u, y = 3 * v }, { x = 1 - 4 * u, y = 3 * v } },
				color = light,
				alpha = 0.5 * knobs.bevel,
				stroke = "medium",
				anims = with(BEVEL, 0),
			})
		)
		table.insert(
			layers,
			draw.path({
				points = {
					{ x = 4 * u, y = 1 - 3 * v },
					{ x = 1 - 3 * u, y = 1 - 3 * v },
					{ x = 1 - 3 * u, y = 4 * v },
				},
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
	local u, v = 2 / WIDTH, 2 / BAR
	local top = 1 - 2 * v
	local layers: { DrawLayer } = {
		draw.rect({ x = 0, y = top, w = 1, h = v, color = "outline" }),
		draw.rect({ x = 3 * u, y = top + v, w = 1 - 6 * u, h = v, color = "on_surface", alpha = 0.2 }),
	}
	for i = 0, 2 do
		local ink: DrawColor = if i % 2 == 0 then "primary" else "outline"
		table.insert(layers, draw.rect({ x = i * u, y = top + v, w = u, h = v, color = ink }))
		table.insert(layers, draw.rect({ x = 1 - (i + 1) * u, y = top + v, w = u, h = v, color = ink }))
	end
	-- Odd, so the dash starts and ends on a lit cell and sits centred.
	local cells = 11
	local start = 0.5 - cells * u / 2
	for i = 0, cells - 1, 2 do
		table.insert(layers, draw.rect({ x = start + i * u, y = top + v, w = u, h = v, alpha = 0.6 }))
	end
	return { layers = layers }
end

local function surfaces(knobs: Knobs): { { role: ThemeSurfaceRole, recipe: DrawRecipe } }
	return {
		{ role = "card", recipe = frame(380, 120, 4, "outline", "card", knobs) },
		{ role = "panel", recipe = frame(380, 64, 2.8, "outline", "card", knobs) },
		{ role = "tile", recipe = frame(180, 110, 4, "outline", "card", knobs) },
		{ role = "tile_primary", recipe = frame(180, 110, 4, "outline", "on_primary", knobs) },
		{ role = "chip", recipe = frame(90, 32, 2.5, "outline", "card", knobs) },
		{ role = "dialog", recipe = frame(312, 200, 5.2, "outline", "card", knobs) },
		{ role = "sheet", recipe = frame(411, 400, 5.2, "outline", "card", knobs) },
		{ role = "toast", recipe = frame(380, 64, 5.2, "outline", "card", knobs) },
		{ role = "input", recipe = frame(380, 56, 1.8, "outline", "card", knobs) },
		{ role = "top_bar", recipe = ledge() },
	}
end

-- Atmosphere -------------------------------------------------------------------------------------

--- Cartridge-paper grain: 1 dp CRT lines, a halftone of 1 dp dots every 12 dp and, staggered from
--- it on a lattice twice as wide, double-size dots in the accent.
local function atmosphere(): DrawRecipe
	return {
		layers = {
			draw.lines({ count = SCANLINES, color = "on_surface", alpha = 0.05 * INTENSITY, stroke = "thin" }),
			draw.dot_grid({
				columns = math.round(WIDTH / CELL),
				r = 0.5 / WIDTH,
				color = "on_surface",
				alpha = 0.08 * INTENSITY,
			}),
			draw.dot_grid({
				columns = math.round(WIDTH / CELL / 2),
				r = 1 / WIDTH,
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
	recipe = function(params)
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
			atmosphere = atmosphere(),
		}
	end,
})
