![DRUCKWERK.](assets/wordmark.svg)

**LABEL PRINTING AUTOMATION**

Local print infrastructure for humans, scripts and agents.

DRUCKWERK is an extensible label-printing platform for Brother P-touch
printers. Design reusable labels, render precise monochrome proofs and print
via a local web studio, a command-line interface or an authenticated HTTP API.
One Rust executable. Direct USB. No cloud, proprietary label editor, Python
or Node runtime.

![Version 0.4.2](https://img.shields.io/badge/version-0.4.2-ff7300?style=flat-square)
![Rust](https://img.shields.io/badge/runtime-Rust-171713?style=flat-square)
![License GPLv3](https://img.shields.io/badge/license-GPLv3-171713?style=flat-square)

[Manual](MANUAL.md) / [API](API.md) /
[Protocol](PROTOCOL.md) / [Contribute](CONTRIBUTING.md)

![DRUCKWERK Studio](assets/studio.webp)

## 01 / GET STARTED

Install Rust and the native C build tools for your platform. Install DejaVu
Sans and DejaVu Sans Mono, in regular and bold, from your package manager or
[DejaVu](https://dejavu-fonts.github.io/). Set `DRUCKWERK_FONT_DIR` to the
folder containing the four TTF files if font discovery fails.

On macOS:

```sh
xcode-select --install
brew install rust
brew install --cask font-dejavu
```

On Debian/Ubuntu:

```sh
sudo apt install build-essential pkg-config libudev-dev fonts-dejavu-core
```

On Windows (untested), use Rust MSVC and Visual Studio C++ Build Tools. See the
[manual](MANUAL.md) for experimental USB driver setup.

From the repository directory:

```sh
cargo generate-lockfile # only if Cargo.lock is absent
cargo test --locked
cargo install --path . --locked
druckwerk serve
```

Open <http://127.0.0.1:8765> and enter the password printed at startup, or
set `DRUCKWERK_PASSWORD` before starting. Rendering and dry runs do not need
a printer. See [MANUAL.md](MANUAL.md) for binary installation and setup.

Connect the PT-2430PC in E mode (not EL), insert a cassette and run:

```sh
druckwerk status
druckwerk print text --tape 12 --set text=TEST --dry-run
druckwerk print text --tape 12 --set text=TEST --yes
```

The final command prints a physical label. Use the actual installed width.

## 02 / STUDIO

| 01 / COMPOSE | 02 / PROOF | 03 / OUTPUT |
| --- | --- | --- |
| Choose a template, tape, length and fields. | Inspect or download a native monochrome PNG. | Set copies and cutting, check the printer and print. |

| Control | Function |
| --- | --- |
| ![Terminal](assets/terminal.svg) | **Terminal** - live API and USB events, search, HEX mode, Copy TX, JSONL export. |
| ![Template manager](assets/template.svg) | **Template manager** - create, edit, preview and save reusable JSON definitions. |
| ![Edit](assets/edit.svg) | Edit a custom definition or clone a built-in template. |
| ![Archive](assets/archive.svg) | Hide without deletion. Drag to Archived or press the archive button. |
| ![Restore](assets/restore.svg) | Restore an archived template to Active. |
| ![Cut](assets/cut.svg) | **CUT** - request leader trim, separate labels, final feed and cut. |
| ![No cut](assets/no-cut.svg) | **NO CUT** - request leader trim, no intermediate cuts, final feed/cut for a continuous strip. |

The terminal and template manager open in their own dialogs. No browser
print confirmation popup. The terminal records API calls and actual USB
transfers. Logs may contain label data; see the manual for retention controls.

### Templates

Nine built-ins are supplied for laboratories, inventory and workshops:

| Template | Use |
| --- | --- |
| microbiology | Sample ID, ECC200 Data Matrix, description, date, note (12 mm only) |
| dna | Construct, identifier, concentration and date |
| reagent | Name, concentration and preparation date |
| aliquot | Parent sample and aliquot identification |
| location | Storage zone and coordinate |
| archive | Object index, title and subtitle |
| cable | Source and destination |
| date | Purpose and date |
| text | General fitted text |

All source definitions live in [templates/](templates/). The
[example definition](templates/custom-template.example.json) is a starting
point for your own labels, not an additional built-in. Built-ins are embedded
at compile time. Custom definitions load at runtime from
`~/.config/druckwerk/templates/` (or `DRUCKWERK_TEMPLATES`). Archive and
revision history are kept in that user directory, not in Git.

Tape selection and template restrictions are validated before printing,
and the actual cassette width is checked over USB. Scan printed codes and
validate tape adhesion for your application before relying on them.

## 03 / AUTOMATION

The CLI and HTTP API use the same Rust rendering and printing functions.

```sh
druckwerk templates
druckwerk tapes
druckwerk template microbiology
druckwerk render microbiology --tape 12 --set id=S427B19A \
  --set 'description=E. coli / pUC19' -o proof.png
druckwerk print text --tape 12 --set 'text=BUFFER / 01' \
  --copies 3 --cut no-cut --dry-run
```

Agents can authenticate with the shared server password as a Bearer token:

```sh
curl -sS http://127.0.0.1:8765/api/dry-run \
  -H "Authorization: Bearer $DRUCKWERK_PASSWORD" \
  -H 'Content-Type: application/json' \
  -H 'X-Druckwerk-Request: 1' \
  -d '{"template":"text","tape":12,"copies":2,"cut":"cut","fields":{"text":"TEST"}}'
```

Use `/api/print` with `"confirm":true` to print. Calls are synchronous. Do
not automatically retry uncertain print submissions. The server binds to
loopback only; use an authenticated SSH tunnel for remote access.

[API reference](API.md) / [OpenAPI document](openapi.json) / [Security](SECURITY.md)

## 04 / COMPATIBILITY

Built for USB-capable Brother P-touch printers. The native backend detects
connected Brother devices and selects a registered printer profile automatically.
The PT-2430PC is hardware-tested; additional profiles are experimental.

| Target | Status |
| --- | --- |
| PT-2430PC / macOS | Initial hardware-tested status, printing and chained cuts |
| PT-2700, PT-2730, PT-P700, PT-P750W | Experimental; single-copy test printing via opt-in |
| Other Brother USB devices | Discoverable; printing blocked until a profile is implemented |
| Linux | Supported; physical USB validation for this release not documented |
| Windows | Experimental; untested |
| Bluetooth / network printers | Not implemented |

Run `druckwerk printers` to discover USB devices and `druckwerk status` to
read the actual installed cassette. The studio selects a detected cassette
when compatible with the current template. To test an experimental profile,
start with `DRUCKWERK_EXPERIMENTAL=1 druckwerk serve`. No unregistered device
receives printer commands. See the manual before test printing.

Supported nominal cassette widths on the PT-2430PC: 3.5, 6, 9, 12, 18 and
24 mm. Multi-copy NO CUT final detachment still needs hardware verification.
Chaining reduces repeated leader waste but cannot remove the mechanical
head-to-cutter distance. Use cutter-safe media only.

New printer profiles and compatibility reports are welcome. Resolution,
printhead width, compression, status framing, tape and cutter capabilities
must be verified for each model; do not simply add its USB product ID.
See [MANUAL.md](MANUAL.md#01--compatibility) and [PROTOCOL.md](PROTOCOL.md).

## 05 / DEVELOPMENT

```text
src/          Rust core, native USB transport, embedded studio and login
assets/       Wordmark and interface SVG icons
templates/    Flat JSON label library and custom-template example
udev/         Optional Linux USB permission rule
scripts/      Release packaging
.github/      CI, issue templates and dependency updates
MANUAL.md     Setup and operations
API.md        HTTP reference
PROTOCOL.md   Printer protocol and research references
```

GitHub Actions is configured for macOS, Linux and Windows on x64 and ARM64.
Tagged builds require a committed Cargo.lock and matching package version.
After all builds pass, CI prepares a draft release with checksums, dependency
notices and corresponding source. Compilation is not a hardware test.
See [RELEASING.md](RELEASING.md) and [CONTRIBUTING.md](CONTRIBUTING.md).

## 06 / LICENSE & THANKS

GNU General Public License version 3 only (GPL-3.0-only). See [LICENSE](LICENSE)
and [NOTICE](NOTICE) for provenance, upstream copyright information and
third-party licensing. The native libusb dependency retains its LGPL terms.

Special thanks to Dominic Radermacher and the ptouch-print contributors,
Huang Rui and the ptouch-rs contributors, Mannes Brak and the thermal-label
contributors, and the rusb, libusb and DejaVu projects.

Independent project. No affiliation with Brother. No warranty.
