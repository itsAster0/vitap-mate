# syntax=docker/dockerfile:1.7
# The PWA's static bundle (webApp), behind the edge Caddy (deploy/railway/caddy routes the PWA host's
# other paths here; /_vtop, /api, /proof, /v1 and /guides never reach this container).
#
# Build context is the repository root (deploy/railway/pwa/railway.json). The bundle is built
# before the image (`./kotlin build` output for webApp, copied to $PWA_DIST): this image only serves it.
FROM alpine:3.23 AS stamp
ARG PWA_DIST=deploy/railway/pwa/dist
ARG APP_VERSION=""
ARG APP_BUILD=""
COPY ${PWA_DIST} /srv
# The service worker's cache is named after the bundle's hash, so each deploy is one new worker
# (and one "Restart" pill), and an unchanged bundle never invalidates anyone's offline copy.
RUN set -eu; \
    cd /srv; \
    test -f index.html && test -f sw.js; \
    build="$(find . -type f ! -name sw.js | LC_ALL=C sort | xargs sha256sum | sha256sum | cut -c1-16)"; \
    sed -i "s/__VITAPMATE_BUILD__/${build}/" sw.js; \
    sed -i "s|<meta name=\"vitapmate-version\" content=\"\">|<meta name=\"vitapmate-version\" content=\"${APP_VERSION}\">|; s|<meta name=\"vitapmate-build\" content=\"\">|<meta name=\"vitapmate-build\" content=\"${APP_BUILD}\">|" index.html

FROM caddy:2.11.9-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0
COPY --from=stamp /srv /srv
COPY <<'CADDY' /etc/caddy/Caddyfile
{
	auto_https off
	admin off
	grace_period 10s
	servers {
		trusted_proxies static private_ranges 100.64.0.0/10
	}
}

:{$PORT:8080} {
	root * /srv
	encode zstd gzip

	header {
		Content-Security-Policy "default-src 'self'; script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self' wss: https:; worker-src 'self'; frame-ancestors 'none'; base-uri 'self'; object-src 'none'"
		X-Content-Type-Options nosniff
		Referrer-Policy strict-origin-when-cross-origin
		-Server
	}

	# Only content-hashed files are immutable: the rest keep their names across builds, so the
	# browser revalidates them (a 304 when unchanged) and a deploy never mixes old and new code.
	@hashed path_regexp [.-][0-9a-f]{8,}\.(?:js|mjs|wasm|css)$
	@icons path /icons/*
	@revalidate {
		not path_regexp [.-][0-9a-f]{8,}\.(?:js|mjs|wasm|css)$
		not path /icons/*
	}
	header @hashed Cache-Control "public, max-age=31536000, immutable"
	header @icons Cache-Control "public, max-age=604800"
	header @revalidate Cache-Control "no-cache"
	header /sw.js Service-Worker-Allowed "/"
	header /manifest.webmanifest Content-Type "application/manifest+json"

	handle /healthz {
		respond "ok" 200
	}

	# Standalone / staging edge routes: when behind the main edge Caddy these are already handled
	# upstream; when exposed directly (e.g. staging *.up.railway.app) this container proxies VTOP
	# to the private proxy service and Convex/verifier calls to BACKEND_UPSTREAM.
	handle /_vtop/* {
		reverse_proxy {$PROXY_HOST:proxy.railway.internal}:8080 {
			lb_try_duration 10s
			lb_try_interval 250ms
		}
	}
	@backend path /api/* /version /proof/v2* /v1/* /guides/* /.well-known/*
	handle @backend {
		reverse_proxy {$BACKEND_UPSTREAM:https://vmate.aster0.dev} {
			header_up Host {upstream_hostport}
		}
	}

	# A missing file is a 404; any other path is a screen of the app (index.html).
	@file path_regexp \.[A-Za-z0-9]+$
	handle @file {
		file_server
	}
	handle {
		rewrite * /index.html
		file_server
	}
}
CADDY
ENV PORT=8080
EXPOSE 8080
CMD ["caddy", "run", "--config", "/etc/caddy/Caddyfile", "--adapter", "caddyfile"]
