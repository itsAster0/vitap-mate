--!strict

local function fields(ctx: AuthCtx, page: string): (SecretHandle?, SecretHandle?)
	local csrf: string? = nil
	local regno: string? = nil
	for _, input in html.find_all(page, "input") do
		local a = input.attrs
		if a.value and a.value:find("%S") then
			if a.name == "_csrf" and not csrf then csrf = a.value end
			if a.name == "authorizedIDX" and a.type == "hidden" and not regno then regno = a.value end
		end
	end
	csrf = csrf or html.js_var(page, "csrfValue")
	regno = regno or html.js_var(page, "id")
	local trimmed = if regno then regno:match("^%s*(.-)%s*$") else nil
	return if csrf and csrf:find("%S") then ctx:seal(csrf) else nil,
		if trimmed and trimmed ~= "" then ctx:seal(trimmed) else nil
end

local function securityOtp(page: string): boolean
	-- The login template also has OTP instructions inside comments and scripts.
	local visible = html.word_text(page):lower()
	if visible:find("security otp", 1, true) or visible:find("otp sent to your registered", 1, true) then
		return true
	end
	for _, tag in { "input", "div", "section", "form", "span" } do
		for _, element in html.find_all(page, tag) do
			local a = element.attrs
			if a.id == "securityOtpCode" or a.id == "otpContent" or (tag == "input" and a.name == "otpCode") then
				return true
			end
		end
	end
	return false
end

local function reply(body: string): (string?, string?)
	local ok, data = pcall(json.decode, body)
	if not ok or type(data) ~= "table" then return nil, nil end
	local status, redirect = data.status, data.redirectUrl
	return if type(status) == "string" then string.upper(status) else nil,
		if type(redirect) == "string" then redirect else nil
end

local function resend(ctx: AuthCtx, csrf: SecretHandle): number?
	for _, path in { "/vtop/resendSecurityOtp", "/vtop/resendSecurityOTP" } do
		local response = ctx:post(path, { { "_csrf", csrf } }, { multipart = true })
		if response.status == 404 then continue end
		local status = reply(response.body)
		local lower = response.body:lower()
		if status == "SUCCESS" or status == "SENT" or status == "VALID" or status == "OK"
			or (not status and response.status >= 200 and response.status < 300 and lower:find("otp") and lower:find("sent")) then
			return time.now_secs()
		end
		break
	end
	return nil
end

-- The transport only accepts paths. Never forward an authority from a redirect.
local function redirectPath(location: string): string?
	return location:match("^(/vtop/.*)$") or location:match("^https://[^/]+(/vtop/.*)$")
		or ("/" .. location):match("^(/vtop/.*)$")
end

local function validate(ctx: AuthCtx, csrf: SecretHandle, issuedAt: number): AuthOutcome
	local code = ctx:ask_otp({ message = "Enter the security OTP sent by VTOP.", issued_at = issuedAt })
	if not code then return { type = "cancelled" } end
	local response = ctx:post("/vtop/validateSecurityOtp", {
		{ "otpCode", code }, { "_csrf", csrf },
	}, { multipart = true })
	local status, redirect = reply(response.body)
	local lower = response.body:lower()
	if response.status == 404 then
		return { type = "failed", message = "Your sign-in session has expired." }
	elseif status == "INVALID" or lower:find("invalid otp") then
		return { type = "failed", message = "Invalid OTP. Please try again." }
	elseif status == "EXPIRED" or (not status and lower:find("expired")) then
		return { type = "failed", message = "OTP has expired. Please resend." }
	elseif status and status ~= "VALID" and status ~= "SUCCESS" and status ~= "OK" then
		return { type = "failed", message = "Verification failed. Please try again." }
	end
	local target = if status == "SUCCESS" then redirect else response.location
	if target and target:find("%S") then
		local path = redirectPath(target)
		if not path then return { type = "failed", message = "Unexpected OTP redirect." } end
		local landing = ctx:get(path)
		if landing.status >= 400 then return { type = "failed", message = "VTOP did not respond." } end
	elseif response.status >= 200 and response.status < 300 then
		local token, regno = fields(ctx, response.body)
		if regno and (token or response.url:match("/vtop/content/*$")) then
			return { type = "signed_in", csrf = token or csrf, regno = regno }
		end
	end
	local content = ctx:get("/vtop/content")
	if content.status >= 200 and content.status < 300 and not content.url:find("/vtop/login") then
		local token, regno = fields(ctx, content.body)
		if token and regno then return { type = "signed_in", csrf = token, regno = regno } end
	end
	return { type = "failed", message = "We could not verify that OTP. Please try again." }
end

return { fields = fields, security_otp = securityOtp, resend = resend, validate = validate, redirect_path = redirectPath }
