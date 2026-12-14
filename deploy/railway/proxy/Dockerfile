# Build context is the repository root (configured via deploy/railway/proxy/railway.json).
FROM oven/bun:1-slim

WORKDIR /app

COPY packages/edge-kit ./packages/edge-kit
COPY proxy/package.json proxy/bun.lock ./proxy/
RUN cd proxy && bun install --frozen-lockfile --production

COPY proxy/src ./proxy/src
COPY rust/vtop-proto/assets/sectigo_dv_r36.pem /app/sectigo_dv_r36.pem

# VTOP omits the Sectigo DV R36 intermediate from its TLS chain; trust it explicitly in Bun.
ENV NODE_EXTRA_CA_CERTS=/app/sectigo_dv_r36.pem \
    PORT=8080

EXPOSE 8080

CMD ["bun", "run", "proxy/src/server.ts"]
