![DRUCKWERK.](assets/wordmark.svg)

# MANUAL

**LABEL PRINTING AUTOMATION / 0.4.2**

DRUCKWERK provides a local web studio, a command-line interface (CLI) and an authenticated HTTP API for printing reusable labels on Brother P-touch printers. The same renderer and native USB backend are used by all three interfaces. No cloud service, external printer CLI or frontend build is required.

## Contents

1. [Compatibility](#01--compatibility)
2. [Installation](#02--installation)
3. [Getting started](#03--getting-started)
4. [Using the web studio](#04--using-the-web-studio)
5. [Cutting and tape handling](#05--cutting-and-tape-handling)
6. [Templates and the template manager](#06--templates-and-the-template-manager)
7. [Terminal and log files](#07--terminal-and-log-files)
8. [CLI and automation](#08--cli-and-automation)
9. [Configuration and security](#09--configuration-and-security)
10. [Troubleshooting](#10--troubleshooting)

## 01 / Compatibility

DRUCKWERK supports macOS and Linux. Windows builds are configured, but Windows is not tested and should be considered experimental.

| Platform | Status |
| --- | --- |
| macOS | Supported; USB status, printing and chained cuts tested on the PT-2430PC. |
| Linux | Supported; USB status, printing and chained cuts tested on the PT-2430PC. |
| Windows | Experimental; build and USB operation not verified. |

**Printer:** Brother PT-2430PC (180 dpi), connected by USB in E mode. Supported nominal tape widths are 3.5, 6, 9, 12, 18 and 24 mm. The installed cassette must match the selected width.

DRUCKWERK recognizes Brother USB devices and selects an implemented profile by USB product ID. The current profiles are:

| Model | USB ID | Support |
| --- | --- | --- |
| PT-2430PC | 04f9:202d | Hardware tested; existing cutting sequence |
| PT-2700 | 04f9:201f | Experimental; legacy raster |
| PT-2730 | 04f9:2041 | Experimental; legacy raster, no leader trim command |
| PT-P700 | 04f9:2061 | Experimental; PackBits and raster-mode switch |
| PT-P750W | 04f9:2062 | Experimental; PackBits, no leader trim command |

Experimental profiles use the existing 180 dpi, 128-dot renderer and accept only one copy per physical job. `druckwerk printers` enumerates USB devices without opening or writing to them. `druckwerk status` queries a recognized printer and reads the cassette automatically. To enable experimental test printing, set `DRUCKWERK_EXPERIMENTAL=1` before launching the CLI or server. Use expendable tape; verify print orientation, size, feeding and cutting before using real labels. Power-cycle or disconnect only when idle; never automatically retry an uncertain print.

Other Brother USB devices are listed but not sent print commands. Multiple recognized printers require disconnecting all but the intended one. Editor Lite mode, Bluetooth, network transport, manual cutters and high-resolution printheads need separate work. A successful build does not establish hardware compatibility.

## 02 / Installation

### Option A: Install a release binary

Download the archive for your operating system and CPU from the project's GitHub Releases, when available. Verify the archive against the published `SHA256SUMS.txt`, extract it and install the fonts described below. The binaries are unsigned and not Apple-notarized; verify their provenance before running them.

On macOS or Linux, open a terminal in the extracted directory:

```sh
./druckwerk serve
```

If needed, make the verified binary executable with `chmod +x druckwerk`.

On Windows, the equivalent is `.\druckwerk.exe serve` in PowerShell. Windows USB operation remains untested.

### Option B: Build from source

**macOS** (using Homebrew):

```sh
xcode-select --install # If not already installed
brew install rust
brew install --cask font-dejavu
```

**Linux** (Debian/Ubuntu example):

```sh
sudo apt update
sudo apt install build-essential pkg-config libudev-dev fonts-dejavu-core
```

Install a current Rust toolchain with Cargo, for example via [rustup](https://rustup.rs/). Use your distribution's corresponding packages on other Linux systems.

**Windows (experimental):** Install Rust with the MSVC toolchain and Visual Studio C++ Build Tools, and install the fonts separately. The printer may need a WinUSB/libusb-compatible driver binding. Changing that binding can interfere with Brother software; do not do so on a production system without a recovery plan.

On any platform, open the repository directory (the one containing `Cargo.toml`):

```sh
cargo generate-lockfile # Only if Cargo.lock is absent
cargo test --locked
cargo run --release --locked -- serve
```

For permanent CLI installation:

```sh
cargo install --path . --locked
```

Ensure Cargo's bin directory is on your PATH, then run `druckwerk serve`. On macOS/Linux, use `export PATH="$HOME/.cargo/bin:$PATH"` if needed. The initial build downloads Rust dependencies and compiles vendored libusb using the native C toolchain. No separately installed P-touch driver, Python, CUPS or Node.js runtime is required.

### Fonts

Install these four DejaVu font files (not bundled):

- `DejaVuSans.ttf`
- `DejaVuSans-Bold.ttf`
- `DejaVuSansMono.ttf`
- `DejaVuSansMono-Bold.ttf`

If font discovery fails, set `DRUCKWERK_FONT_DIR` to the directory containing them before starting DRUCKWERK. The renderer uses simple glyph placement; advanced shaping of complex scripts is not implemented.

## 03 / Getting started

### Connect the printer

1. On the PT-2430PC, switch to **E**, not EL, and power it off and on. On a P700/P750W, disable Editor Lite according to the printer manual.
2. Connect USB, allow the accessory if macOS asks, and close other Brother applications.
3. Insert a cassette and note its width.
4. Run `druckwerk printers` to discover devices, then `druckwerk status` to check the connection and cassette.

On Linux, if access is denied, review the included [udev rule](udev/70-druckwerk.rules). It grants access to the local desktop user through `uaccess` on compatible systems. Install it if appropriate and reconnect the printer:

```sh
sudo install -m 644 udev/70-druckwerk.rules /etc/udev/rules.d/70-druckwerk.rules
sudo udevadm control --reload-rules
```

Do not run the web server as root.

### Open the studio

```sh
druckwerk serve
```

Visit <http://127.0.0.1:8765> in your browser. The access page asks for one password, without a username. Use the temporary password printed in the launching terminal, or configure your own with `DRUCKWERK_PASSWORD` (see [configuration](#09--configuration-and-security)).

You can render and preview labels without a connected printer. Physical printing requires USB access. Stop the server with Ctrl+C when finished.

### Print your first label

Insert a 12 mm cassette. In the studio select `TYPE / general`, set the tape width to 12 mm, enter `TEST`, and press **Render ->**. Inspect the proof, select one copy and CUT, then press **PRINT ->**. The first test should use inexpensive tape and no valuable specimens.

## 04 / Using the web studio

The main workspace is deliberately small: Compose on the left, Proof and Output on the right. The terminal and template manager open in separate dialogs, without expanding the main page.

### Header controls

| Icon / control | Action |
| --- | --- |
| ![Terminal](assets/terminal.svg) | Open the live terminal. USB transfers and HTTP requests are recorded even when the dialog is closed. |
| ![Template manager](assets/template.svg) | Open the template library and JSON editor. Create, edit, archive and restore templates. |
| `Log out ->` | End the current browser session. |

### 01 / COMPOSE

- **Template:** Select a label design. Its required fields and compatible cassette widths appear automatically.
- **Cassette / mm:** Select the tape actually installed in the printer. The template must support that width.
- **Artwork / mm:** Set the desired printed artwork length. This is not the final cut length, which includes physical feed and cutter margins.
- **Fields:** Enter the text, identifiers or other values required by the selected template. Required fields must be filled.
- **Example:** Populate the fields with example data. Replace these values before printing real labels.
- **Render ->:** Generate a new proof. Changing the template, dimensions or field values invalidates the previous proof.

### 02 / PROOF

Inspect the rendered label before printing. The preview is generated from the same native monochrome raster used for USB printing, not a browser screenshot. The displayed dimensions describe the artwork, and **PNG [download]** saves the rendered image.

Check for clipped or unreadably small text, a clear barcode quiet zone, and sufficient space around the label. For small tubes, test scanability after applying the label to the curved surface.

### 03 / OUTPUT

Set **Copies** (1-20) and choose a cut mode. Orange indicates the selected mode.

| Icon / control | Action |
| --- | --- |
| ![Cut](assets/cut.svg) | **CUT:** Trim the leading waste and separate individual labels. |
| ![No cut](assets/no-cut.svg) | **NO CUT:** Trim the leader, leave labels joined and request final feed/cut. |
| `?` | Hover or focus to read the cutting-mode explanation. |
| `Check printer` | Detect the printer and its installed cassette. Select the detected width if compatible with the template; regenerate the proof if the width changes. An incompatible cassette is reported, not silently accepted. |
| `PRINT ->` | Submit the current label. Requires a valid proof. |

There is no print confirmation popup. Pressing PRINT starts a physical job, and the controls are locked while it runs. Progress and errors appear inline and in the terminal. Render a fresh proof after a print error. Never retry a failed or uncertain job until you have inspected the physical output.

## 05 / Cutting and tape handling

CUT is the default production mode. Both modes request a leading trim and a final feed; they differ only in the cuts between labels.

| Mode | Leader | Between copies | End of batch |
| --- | --- | --- | --- |
| CUT | Trim | Cut | Feed and cut |
| NO CUT | Trim | Leave joined | Request feed and final cut |

For a single label, both modes use the same command sequence. For multiple labels, NO CUT is intended to produce a single detached strip. Final detachment in this mode still needs hardware verification. If the strip stays attached, use the physical Feed & Cut button once the printer is idle.

The mechanical distance between the print head and cutter requires approximately 25 mm of initial leader. DRUCKWERK cannot eliminate this distance. Chaining saves tape by avoiding a separate leader for each copy. Leader trimming may depend on the firmware and artwork length. Use only cutter-safe tape; measure actual output dimensions before settling on production sizes.

## 06 / Templates and the template manager

### Built-in library

| Template ID | Purpose | Tape widths (mm) |
| --- | --- | --- |
| `microbiology` | Sample ID, Data Matrix, description, date, note | 12 only |
| `dna` | Construct ID, name, concentration, date | 12, 18, 24 |
| `reagent` | Name, concentration, preparation date | 9, 12, 18, 24 |
| `aliquot` | Parent sample and aliquot identification | 9, 12, 18, 24 |
| `location` | Storage zone, coordinate, description | 9, 12, 18, 24 |
| `archive` | Object index, title, subtitle | 9, 12, 18, 24 |
| `cable` | Source and destination | 6, 9, 12, 18, 24 |
| `date` | Purpose and date | All |
| `text` | General single-line text | All |

The microbiology template uses a 32 mm default artwork length on 12 mm tape. Its 16x16 ECC200 Data Matrix contains only the sample ID. Each module is 3 printer dots, with a two-module quiet zone (60x60 dots total, about 8.47 mm square). The encoder accepts ASCII and has 12 data codewords; digit pairs are compressed, allowing up to 24 consecutive digits. Mixed identifiers have a lower capacity. The renderer rejects IDs that do not fit. Reagent labels are identification labels, not regulatory hazard labels.

### Create or edit a template

Open the template manager using the header icon.

| Icon / control | Action |
| --- | --- |
| ![Edit](assets/edit.svg) | Load a template into the JSON editor. Built-ins are cloned to a unique custom ID. |
| `New +` | Create a new custom draft. |
| `Preview draft` | Validate and render the draft at its default size using example fields. |
| `Replace existing custom ID` | Explicitly allow saving over a custom definition. |
| `Save template` | Save a valid definition and select it in Compose. |

A template is a JSON definition, not an image. It specifies allowed tape widths, default/minimum/maximum artwork length, field names and drawing elements. The editor uses JSON with a rendered draft proof rather than a drag-and-drop layout canvas.

To start, clone an existing template or use [the custom example](templates/custom-template.example.json). Edit field definitions and element positions. Layout boxes are normalized `[x, y, width, height]` coordinates relative to the usable artwork area. Supported elements are `text` (with `{field}` placeholders), `rect` and `matrix`. Available fonts are `sans`, `sans-bold`, `mono` and `mono-bold`.

Preview the draft, save it and render again with your real data. Selecting another draft replaces unsaved changes; closing the dialog or archiving a template does not discard the current draft.

### Archive and restore

| Icon | Action |
| --- | --- |
| ![Archive](assets/archive.svg) | Hide a template from Compose and the active API catalogue. |
| ![Restore](assets/restore.svg) | Make an archived template active again. |

Drag a template from Active to Archived, or use its archive button. To restore it, drag it back or use the restore button. Both built-in and custom templates can be archived. At least one active template must remain. Nothing is permanently deleted by the manager.

### Template storage

Built-ins are embedded from [templates/](templates/) at compile time. Custom definitions live in `~/.config/druckwerk/templates/`, or the directory selected by `DRUCKWERK_TEMPLATES`. The library also loads custom JSON files placed there manually. Use a unique ID; the editor reserves built-in IDs, although legacy filesystem overrides may still load.

The `.archived/` directory contains visibility markers and `.history/` contains previous versions of overwritten custom templates. Back up the entire custom template directory, including these hidden subdirectories. Refresh the browser after editing files externally. Avoid editing a template between rendering and printing, because the server renders it again for the actual print job.

## 07 / Terminal and log files

Open the terminal. It scrolls within its own dialog. All processed API requests, including agent-triggered jobs, share the same journal as the studio. Events include a UTC timestamp, request ID, source and message, so a print can be followed from request through rendering, USB submission and completion.

| Control | Function |
| --- | --- |
| Verbose / HEX | Show raw USB transfer bytes, including raster data. These are captured even when the checkbox is off. |
| Filter / source selector | Search messages or request IDs; restrict to API, USB, RENDER, SYSTEM or AUTH. |
| Follow | Automatically scroll to new entries. Disable it to inspect earlier events. |
| Copy log | Copy retained matching journal entries. |
| Copy TX | Concatenate recorded successful or partial outgoing USB transfers for the latest retained print request. Diagnostic data, not a replay command. |
| JSONL [download] | Export the retained live journal, including wire events. |
| Clear view | Clear the visible history without deleting disk records. |
| Close x | Close the dialog; recording continues. |

The in-memory journal retains up to 100,000 events or 32 MiB of message text; the terminal shows the latest 1,200 matching entries. Direct CLI processes do not stream to the server journal. Use the HTTP API for centralized logging.

### Disk recording

Server logs are stored as JSON Lines in `~/.local/state/druckwerk/logs/`, or `$XDG_STATE_HOME/druckwerk/logs/` when configured. Each server session retains up to four 16 MiB parts; older sessions remain until removed manually. New log files and directories use private permissions on Unix. The download button exports the current retained live journal, not all previous disk sessions.

Label fields, specimen IDs and raster data can be present in logs. Passwords and session tokens are excluded. Protect or delete logs according to your data retention policy. For temporary sessions without disk recording:

```sh
DRUCKWERK_LOG_DIR=off druckwerk serve
```

Live logging remains available. Disk recording failures are shown in the terminal footer and do not replay or cancel print jobs.

## 08 / CLI and automation

All commands below assume DRUCKWERK is installed. During development, replace `druckwerk` with `cargo run --release --`.

```sh
druckwerk --help
druckwerk tapes
druckwerk templates
druckwerk template microbiology
druckwerk printers
druckwerk status
```

Render an image without USB:

```sh
druckwerk render microbiology --tape 12 --length 32 \
  --set id=S427B19A --set 'description=E. coli / pUC19' \
  --set note=A01 -o sample.png
```

Validate a print job without consuming tape, then print it if ready:

```sh
druckwerk print text --tape 12 --length 32 --set text=TEST \
  --copies 3 --cut cut --dry-run

druckwerk print text --tape 12 --length 32 --set text=TEST \
  --copies 3 --cut cut --yes
```

Use `--cut no-cut` for a continuous strip. The CLI requires `--yes` for physical output. `--dry-run` never opens USB. For automation, pass a JSON field object from a file or stdin:

```sh
printf '%s' '{"text":"BUFFER / 01"}' | \
  druckwerk --json print text --tape 9 --data - --yes
```

Successful non-server commands emit JSON. Runtime errors with `--json` emit JSON to stderr and exit 2; argument parsing errors use Clap's normal output. Use the authenticated [HTTP API](API.md) for integrations with other software or agents. API jobs appear in the web terminal; standalone CLI jobs do not.

## 09 / Configuration and security

| Setting | Purpose |
| --- | --- |
| `DRUCKWERK_PASSWORD` | Shared password for studio and API. If unset, a random temporary password is printed at startup. |
| `DRUCKWERK_FONT_DIR` | Directory containing the four DejaVu fonts. |
| `DRUCKWERK_TEMPLATES` | Custom template directory. |
| `DRUCKWERK_LOG_DIR` | Log directory override, or `off` for memory-only logging. |
| `DRUCKWERK_EXPERIMENTAL=1` | Enable one-copy test printing on the experimental printer profiles. |
| `DRUCKWERK_USB_TRACE=1` | Print detailed USB diagnostics to the launching terminal. |
| `druckwerk serve --port 8766` | Use a different local HTTP port. |

On macOS zsh, set your password without typing it into shell history:

```zsh
read -rs 'DRUCKWERK_PASSWORD?DRUCKWERK password: '
echo
export DRUCKWERK_PASSWORD
druckwerk serve
```

The password must contain 12-256 printable ASCII characters without spaces. Use a long random secret; the application does not persist it. Browser sessions last up to 12 hours or until logout or server restart. Repeated failed browser logins are temporarily rate-limited.

The server binds only to `127.0.0.1` and uses plain HTTP, not HTTPS. Do not expose it directly to the network. For remote access, use an authenticated SSH tunnel. Do not commit credentials or enter secrets into label fields. The application has not undergone an independent security audit. See [SECURITY.md](SECURITY.md).

## 10 / Troubleshooting

| Problem | What to check |
| --- | --- |
| Printer not found | E mode, power, USB cable, macOS accessory permission, other printer software and Linux udev permissions. |
| Status timeout while idle | Try `druckwerk status --initialize` only when the printer is idle. |
| Cassette mismatch | Select the installed width. Some templates accept only specific tapes. |
| Missing font | Install all four DejaVu TTF files or set `DRUCKWERK_FONT_DIR`. |
| PRINT disabled | Render a fresh proof; confirm copies are between 1 and 20 and no job is running. |
| Data Matrix does not scan | Check the ID length, contrast, quiet zone, print quality and tube curvature. |
| Label remains inside the printer | Wait for idle, then use physical Feed & Cut. Inspect the result before another job. |
| Print error or timeout | Inspect output, then review the terminal in verbose mode. Do not automatically retry. |

The driver validates cassette width and readiness before each copy, waits for completion/idle events, and stops after a 60-second event timeout rather than replaying raster data. `completed` means a completion event was received for every copy; `ready_after_submission` means at least one copy returned an idle phase without that event. Neither result verifies physical print quality or cutter position. USB locking coordinates DRUCKWERK processes for the same user, not other printer software.

To diagnose a problem, save the request ID, printer model, tape width, operating system and relevant log entries. For more detail, run `DRUCKWERK_USB_TRACE=1 druckwerk serve` and inspect the raw transfers. Redact specimen data before sharing logs publicly.

For developers: [API reference](API.md) / [USB protocol](PROTOCOL.md) / [Contributing](CONTRIBUTING.md).
