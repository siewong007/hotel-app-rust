# Multi-stage Dockerfile for React Frontend
# Stage 1: Build the application
FROM oven/bun:1.3.14-alpine AS builder

# Set working directory
WORKDIR /app

# Copy package files
COPY package.json bun.lock ./

# Install dependencies from the lockfile for reproducible builds.
# `bun ci` fails if package.json and bun.lock are out of sync,
# which surfaces dependency drift at build time instead of silently resolving it.
RUN bun ci

# Copy source code
COPY . .

# Build arguments for environment variables
# Empty by default: the browser uses its current origin and the public reverse
# proxy forwards API paths. Set this only for an intentional API-origin override.
ARG VITE_API_URL
ARG VITE_ENVIRONMENT=production
# Google Identity Services client id. Empty by default, which makes
# GoogleSignInButton render nothing -- "Google sign-in unavailable", not an
# error. Vite inlines VITE_* at build time, so this must be supplied here as a
# build argument; setting it in the container environment has no effect. It
# must be the same OAuth client as the backend's GOOGLE_CLIENT_ID, or token
# verification rejects the audience. A client id is public by design and ships
# in the bundle either way, so it is not a secret.
ARG VITE_GOOGLE_CLIENT_ID
# Cloudflare Turnstile SITE key -- the public half, which ships inside the page
# HTML by design and is not a secret. Empty by default, which makes the auth
# pages skip the challenge entirely. Like every VITE_* value this is inlined at
# build time, so changing it needs an image rebuild, not a restart. The SECRET
# half never appears here: it belongs only to the backend, which is the only
# side that calls siteverify. Supplying the same string for both is the one
# mistake that silently disables the protection -- the backend refuses to boot
# on it rather than serving an open door.
ARG VITE_TURNSTILE_SITE_KEY
ARG VITE_APP_COMMIT=""
ARG VITE_APP_BUILT_AT=""
# Comma-separated bounded contexts routed via Connect/gRPC-Web (`rooms,housekeeping,maintenance,guests`).
# Empty by default (REST everywhere).
ARG VITE_GRPC_CONTEXTS=

# Set environment variables for build
ENV VITE_API_URL=$VITE_API_URL
ENV VITE_ENVIRONMENT=$VITE_ENVIRONMENT
ENV VITE_GOOGLE_CLIENT_ID=$VITE_GOOGLE_CLIENT_ID
ENV VITE_TURNSTILE_SITE_KEY=$VITE_TURNSTILE_SITE_KEY
ENV VITE_APP_COMMIT=$VITE_APP_COMMIT
ENV VITE_APP_BUILT_AT=$VITE_APP_BUILT_AT
ENV VITE_GRPC_CONTEXTS=$VITE_GRPC_CONTEXTS
ENV NODE_ENV=production

# Build the application
RUN bun run build

# Stage 2: Serve with Nginx
# Version-pinned (was floating nginx:alpine) so two deploys of the
# same commit cannot get different web servers.
FROM nginx:1.31-alpine

# Install curl for health checks
RUN apk add --no-cache curl

# Copy custom nginx configuration
COPY nginx.conf /etc/nginx/conf.d/default.conf

# Copy built files from builder stage
COPY --from=builder /app/dist /usr/share/nginx/html

# Create non-root user for nginx (keep static webroot root-owned read-only to appuser)
RUN addgroup -g 1000 appuser && \
    adduser -D -u 1000 -G appuser appuser && \
    chmod -R a+rX /usr/share/nginx/html && \
    chown -R appuser:appuser /var/cache/nginx && \
    chown -R appuser:appuser /var/log/nginx && \
    touch /var/run/nginx.pid && \
    chown -R appuser:appuser /var/run/nginx.pid

# Expose port 80
EXPOSE 80

# Health check
HEALTHCHECK --interval=30s --timeout=10s --start-period=30s --retries=3 \
    CMD curl -f http://localhost:80/ || exit 1

# Switch to non-root user
USER appuser

# Start nginx
CMD ["nginx", "-g", "daemon off;"]
