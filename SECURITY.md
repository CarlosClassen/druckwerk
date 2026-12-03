# SECURITY

The service is intended for loopback only.

Do not expose its HTTP port to the internet or untrusted LANs. Use an SSH
local tunnel for remote use. One shared password grants print and template
management privileges. Rotate it by restarting the server. Browser sessions
expire after 12 hours or logout; a restart invalidates sessions.

Logs can contain IDs, metadata and raw raster bytes. Disable persistent logs
with DRUCKWERK_LOG_DIR=off when needed. This is not an audited security
boundary for multi-user or regulated production environments. Review
reverse-proxy, TLS and authentication requirements before any deployment
beyond loopback. Do not automatic replay after ambiguous USB errors.
