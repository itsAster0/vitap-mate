--!strict

local otp = import("vtop/otp")

local function captchaSource(page: string): string?
	local fallback: string? = nil
	for _, img in html.find_all(page, "img") do
		local src = img.attrs.src
		if src and src:find("^data:image/") and src:find("base64,", 1, true) then
			local classes = " " .. text.collapse_ws(img.attrs.class or "") .. " "
			if classes:find(" form-control ", 1, true) and classes:find(" img-fluid ", 1, true)
				and classes:find(" bg-light ", 1, true) and classes:find(" border-0 ", 1, true) then
				return src
			end
			fallback = fallback or src
		end
	end
	return fallback
end

local function badPassword(page: string): boolean
	for _, tag in { "span", "div" } do
		for _, alert in html.find_all(page, tag) do
			local classes = " " .. text.collapse_ws(alert.attrs.class or "") .. " "
			if alert.attrs.role == "alert" and (classes:find(" text-danger ", 1, true) or classes:find(" alert-danger ", 1, true)) then
				local message = html.word_text(alert.inner):lower()
				if message:find("invalid username/password") or message:find("invalid loginid/password") then return true end
			end
		end
	end
	return false
end

local function follow(ctx: AuthCtx, response: HttpResponse): HttpResponse
	for _ = 1, 5 do
		if response.status < 300 or response.status >= 400 or not response.location then break end
		local path = otp.redirect_path(response.location)
		if not path then break end
		response = ctx:get(path)
	end
	return response
end

local function ok(response: HttpResponse): boolean
	return response.status >= 200 and response.status < 300
end

local function run(ctx: AuthCtx): AuthOutcome
	local landing = follow(ctx, ctx:get("/vtop/open/page"))
	local csrf = otp.fields(ctx, landing.body)
	if not ok(landing) or not csrf then
		return { type = "failed", message = "VTOP's sign-in page didn't load properly. Please try again." }
	end
	for _ = 1, 40 do
		local image: string? = nil
		for _ = 1, 20 do
			local setup = follow(ctx, ctx:post("/vtop/prelogin/setup", { { "_csrf", csrf }, { "flag", "VTOP" } }))
			if not ok(setup) then return { type = "failed", message = "VTOP isn't responding. Please try again." } end
			image = captchaSource(setup.body)
			if image then break end
		end
		if not image then return { type = "captcha_refused" } end
		local answer = captcha.solve(image)
		if not answer then return { type = "failed", message = "Could not read VTOP's CAPTCHA." } end
		local issuedAt = time.now_secs()
		local response = follow(ctx, ctx:post("/vtop/login", {
			{ "_csrf", csrf }, { "username", ctx.username }, { "password", ctx.password }, { "captchaStr", answer },
		}))
		local page = response.body
		if page:find("Invalid Captcha", 1, true) then continue end
		if badPassword(page) then
			return { type = "bad_password", message = "Invalid username or password." }
		end
		local token, regno = otp.fields(ctx, page)
		if ok(response) and token and regno and not response.url:find("error") then
			return { type = "signed_in", csrf = token, regno = regno }
		end
		if otp.security_otp(page) then
			return otp.validate(ctx, token or csrf, issuedAt)
		end
		return { type = "failed", message = "Couldn't finish signing in to VTOP. Please try again." }
	end
	return { type = "captcha_refused" }
end

return auth_flow({ name = "login", run = run })
