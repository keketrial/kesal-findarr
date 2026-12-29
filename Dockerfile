# Interface (React), puis serveur (Rust, binaire statique avec l'interface dedans) : une seule image minuscule, un seul port.
# L’interface n’est que des fichiers statiques : on la prépare sur la machine qui construit, sans émuler le processeur visé.
FROM --platform=$BUILDPLATFORM node:20-alpine AS ui
WORKDIR /ui
COPY frontend/package*.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY server/Cargo.toml server/Cargo.lock server/build.rs ./
# Dépendances d'abord : elles ne sont recompilées que si Cargo.toml change.
RUN mkdir -p src ui && echo "fn main() {}" > src/main.rs && touch src/lib.rs ui/.gitkeep \
 && cargo build --release --locked && rm -rf src ui
COPY server/src ./src
COPY server/locales ./locales
COPY --from=ui /ui/build ./ui
RUN touch src/main.rs src/lib.rs && cargo build --release --locked

FROM alpine:3.20
RUN apk add --no-cache tini su-exec
COPY entrypoint.sh /entrypoint.sh
COPY --from=build /src/target/release/kesal-findarr /usr/local/bin/kesal-findarr
ENV PORT=3085 IN_DOCKER=1
EXPOSE 3085
VOLUME /data
HEALTHCHECK --interval=30s --timeout=5s --retries=3 CMD wget -qO- http://127.0.0.1:$PORT/api/auth/status >/dev/null || exit 1
ENTRYPOINT ["/sbin/tini", "--", "/entrypoint.sh"]
CMD ["kesal-findarr"]
