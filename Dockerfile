FROM node:24-alpine AS frontend-build
WORKDIR /build/frontend

COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci --fetch-retries=5 --fetch-timeout=300000
COPY frontend/ ./
RUN npm run build

FROM rust:1-bookworm AS backend-build
WORKDIR /build

RUN apt-get update \
&& apt-get install -y --no-install-recommends libpq-dev pkg-config \
&& rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY migrations ./migrations
RUN cargo build --release --bin paa

FROM debian:bookworm-slim AS runtime
ARG APP_VERSION=dev

RUN apt-get update \
&& apt-get install -y --no-install-recommends ca-certificates libpq5 \
&& rm -rf /var/lib/apt/lists/* \
&& useradd --system --create-home --home-dir /app --shell /usr/sbin/nologin paa \
&& install -d -o paa -g paa /app/uploads

WORKDIR /app
COPY --from=backend-build /build/target/release/paa /usr/local/bin/paa
COPY --from=frontend-build /build/frontend/dist/frontend/browser ./frontend
RUN chown -R paa:paa /app/frontend

ENV FRONTEND_DIR=/app/frontend
ENV ATTACHMENT_DIR=/app/uploads
LABEL org.opencontainers.image.version=$APP_VERSION

USER paa
EXPOSE 3000
ENTRYPOINT ["/usr/local/bin/paa"]
