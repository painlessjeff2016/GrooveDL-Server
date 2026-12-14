# GrooveDL Server

Optional self-hosted, multi-user metadata synchronization for GrooveDL. No audio streaming or storage.

## Development foundation

Run `docker compose up --build -d`, then `curl http://localhost:8787/health`.

This initial version has no authentication or sync endpoints. Keep it bound to localhost; do not expose it through a tunnel yet.
