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
