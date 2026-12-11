# Interface (React) puis serveur (Node) : une seule image, un seul port.
FROM node:20-alpine AS ui
WORKDIR /ui
COPY frontend/package*.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

FROM node:20-alpine
WORKDIR /app
COPY backend/package*.json ./
RUN npm ci --omit=dev
COPY backend/ ./
COPY --from=ui /ui/build ./public
ENV NODE_ENV=production PORT=3085
EXPOSE 3085
VOLUME /data
HEALTHCHECK --interval=30s --timeout=5s --retries=3 CMD wget -qO- http://127.0.0.1:3085/api/auth/status >/dev/null || exit 1
CMD ["node", "server.js"]
