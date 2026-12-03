# API / DRUCKWERK.

**HTTP API v1 / 0.4.2**

DRUCKWERK exposes a local HTTP API for scripts, applications and agents. Start the server with `druckwerk serve`. The default base URL is:

```text
http://127.0.0.1:8765
```

Requests and responses use JSON unless noted otherwise. All API requests require the shared password used by the web studio. The API does not require a browser login.

## 01 / Authentication

Send the password in the `Authorization` header:

```http
Authorization: Bearer YOUR_PASSWORD
```

HTTP Basic authentication with username `druckwerk` and the same password also works. Send credentials explicitly; there is no Basic authentication challenge.

For every POST, include both additional headers:

```http
Content-Type: application/json
X-Druckwerk-Request: 1
```

The examples assume `DRUCKWERK_PASSWORD` is set in the client's environment to the actual server password. Use the temporary password printed at startup or your configured password. Never put it in a URL or label payload.

The server is loopback-only and uses HTTP, not HTTPS. Do not expose its port directly to a network. An authenticated SSH tunnel is suitable for remote clients.

## 02 / Print a label

Discover templates and their fields:

```sh
curl -sS http://127.0.0.1:8765/api/templates \
  -H "Authorization: Bearer $DRUCKWERK_PASSWORD"
```

Prepare a job and validate it without accessing the printer:

```sh
curl -sS http://127.0.0.1:8765/api/dry-run \
  -H "Authorization: Bearer $DRUCKWERK_PASSWORD" \
  -H 'Content-Type: application/json' \
  -H 'X-Druckwerk-Request: 1' \
  -d '{
    "template": "microbiology",
    "tape": 12,
    "length": 32,
    "copies": 2,
    "cut": "cut",
    "fields": {
      "id": "S427B19A",
      "description": "E. coli / pUC19",
      "note": "A01"
    }
  }'
```

To print, send the same job to `POST /api/print` with `"confirm": true` added. For example:

```sh
curl -sS http://127.0.0.1:8765/api/print \
  -H "Authorization: Bearer $DRUCKWERK_PASSWORD" \
  -H 'Content-Type: application/json' \
  -H 'X-Druckwerk-Request: 1' \
  -d '{"template":"text","tape":12,"copies":1,"cut":"cut","confirm":true,"fields":{"text":"TEST"}}'
```

The final request prints a physical label. The installed cassette must match the requested width. Use `/api/status` to read the installed width before composing a job. Experimental profiles require server-side opt-in and allow one copy per physical job. Dry-run validates artwork and the generic cut plan, not connected hardware. API jobs appear in the web terminal automatically.

### Job parameters

| Field | Type | Meaning |
| --- | --- | --- |
| `template` | string | Required active template ID. |
| `tape` | number | Cassette width in mm; defaults to template setting. |
| `length` | number | Artwork length in mm; defaults to template setting. |
| `fields` | object | Template field IDs mapped to string values. Supply required fields. |
| `copies` | integer | 1-20; default 1. Used for print and dry-run. |
| `cut` | string | `cut` (default) or `no-cut`. Used for print and dry-run. |
| `confirm` | boolean | Must be `true` for physical printing. |

`cut` separates individual labels. `no-cut` leaves copies joined and requests final feed/cut. See the [manual](MANUAL.md#05--cutting-and-tape-handling) for hardware limitations.

## 03 / Endpoint reference

All paths below are relative to the base URL. Send `{}` for POST endpoints that take no parameters.

| Method | Path | Request / result |
| --- | --- | --- |
| GET | `/api/version` | Application and API versions, implemented printer profiles (`models`). |
| GET | `/api/printers` | Connected Brother USB devices and profile capabilities; no printer commands sent. |
| GET | `/api/templates` | Active and archived template definitions, built-in IDs and tape widths. |
| POST | `/api/status` | `{}`; reads the detected printer model, cassette width, media, readiness and support level. |
| POST | `/api/preview` | Job; returns metadata and `png` (base64-encoded PNG, no data URI prefix). |
| POST | `/api/dry-run` | Job; validates fields, layout and cut plan without USB. |
| POST | `/api/print` | Job with `confirm:true`; submits physical output and returns print status. |
| POST | `/api/templates/preview` | Raw template JSON; renders example fields. |
| POST | `/api/templates/save` | `{"template":{...},"overwrite":false}`; saves a custom template. |
| POST | `/api/templates/archive` | `{"id":"text","archived":true}`; hide a template. Set `archived` to `false` to restore. |
| GET | `/api/logs?after=0` | Journal events; use the returned `next` as the next `after` cursor while `more` is true. |
| GET | `/api/logs/export` | Download the retained journal as JSON Lines. |
| GET | `/api/openapi` | Full machine-readable [OpenAPI specification](openapi.json). |

Template save/preview accept the same schema as the JSON files in [templates/](templates/). The server reserves built-in IDs and requires explicit overwrite for existing custom IDs. At least one active template must remain. Logs may contain sample data and USB raster bytes.

## 04 / Responses and errors

Most successful requests return HTTP 200 and a JSON object with a `request_id`. Preview responses include `dots`, `tape_mm`, `artwork_length_mm`, resolved `fields` and `png`. Dry-run responses include the `cut_plan`.

| HTTP status | Meaning |
| --- | --- |
| 200 | Request processed successfully. |
| 400 | Invalid input, rendering or printer error. See the JSON `error` field. |
| 401 | Missing or incorrect credentials. |
| 403 | Invalid Host or Origin. |

Print requests are synchronous. Allow up to 60 seconds per copy for printer events, plus time for USB transfers. A `completed` status indicates completion notifications for every copy; `ready_after_submission` indicates an idle event was used for at least one copy. Neither guarantees print quality or physical cut. Disconnecting the client does not cancel a submitted job. Concurrent physical jobs are prevented by the printer lock. There is no durable job queue or idempotency key in this release.

**Do not retry uncertain print submissions automatically.** A lost response or error may occur after a label has already printed. Inspect the output and consult the journal using the request ID before submitting another job.

For setup, template editing, cutting and logging configuration, see [MANUAL.md](MANUAL.md).
