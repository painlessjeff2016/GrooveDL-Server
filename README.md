# GrooveDL Server

Optional self-hosted multi-user music metadata synchronization. No audio streaming or storage.

## Local development

Set GROOVEDL_PORT (default 8787) and GROOVEDL_SETUP_TOKEN (random secret, at least 32 characters) in the ignored .env file. Run docker compose up --build -d. Check /health.

## Authentication API v1

POST /api/v1/setup with X-Setup-Token header and JSON username, password (12–256 bytes), device. Only succeeds before any user exists. Remove setup token after setup.
POST /api/v1/login with same JSON credentials.
POST /api/v1/register with same credentials plus invitation.
Responses contain token, device_id, user_id. Store token securely. Send Authorization: Bearer TOKEN on authenticated requests.
GET /api/v1/me
POST /api/v1/invitations (admin only, single use, expires in 24 hours)
GET /api/v1/devices
DELETE /api/v1/devices/{id} (own devices only)
POST /api/v1/logout

Keep bound to localhost. This development milestone requires testing, rate limiting and security review before remote exposure. Web UI and metadata sync are not implemented yet.

## Web dashboard (0.2.1)
Open http://localhost:8787/ (or your configured port). Sign in or register with an invitation. Admins can list users and generate invitations. All users can list and revoke their own devices. Browser tokens are held in memory; reloading requires signing in again and creates a new device session. Use Sign out to revoke the current session. Library features are placeholders until synchronization is implemented. Keep local until rate limiting and security testing are complete.
