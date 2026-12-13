# vmate-proxy

The Cloudflare Worker behind the app's Proxy route. A phone on that route signs in to
VTOP and fetches it itself, but through this Worker: the requests are the same, and
VTOP's uncompressed pages reach the phone compressed. Only `/vtop/` paths are forwarded,
to `https://vtop.vitap.ac.in` and nowhere else. It keeps no state and logs no request.

The read pages listed in `src/trim.ts` are also trimmed (comments, styles, presentational
attributes, indentation) and answered `304` when unchanged, if the phone asks with
`X-Vmate-Optimize: 1`. Every other page passes through untouched: outing pages keep their limits
in inline script and VTOP's message in a `style`, and sign-in, OTP and writes are never rewritten.
To add a page, give it a fixture in `rust/vtop-proto/tests/fixtures/` and list it in
`src/trim.ts`, `vmate-core`'s `route.rs` and `rust/vmate-shared/vectors/proxy_trim.json`; after
changing the trimmer run `bunx vitest run -u` here, then `cargo test -p vtop-proto --test parsers`,
which parses every fixture raw and trimmed.

Phones learn its URL from Convex (`proxy:info`, the `PROXY_URL` env), so it can move without an app update.

```sh
bun install
bun run check && bun run test
bunx wrangler deploy      # manual deploy; main auto-deploys via Cloudflare Workers Builds
```

The phone swaps VTOP's origin for this Worker's on each request (`vmate-core` `route.rs`),
and this Worker swaps it back on the way in and out: `Location`, `Origin` and `Referer`
name VTOP to VTOP and the Worker to the phone, and cookies lose their `Domain`. Its own
errors are JSON 502-504, which the phone reads as the route failing (then Direct for
5 minutes, except that a write is never sent again); VTOP's errors come through as they are.
