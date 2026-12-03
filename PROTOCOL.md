# Native P-touch transport

Native Rust implementation of the PT-2430PC wire protocol, informed by the references below. This is not a clean-room provenance claim. It does not vendor, download, execute or build another printer project. References:

- PT-2430PC-tested implementation: https://github.com/schulzh/ptouch-print
- Model IDs and original uncompressed raster framing: https://git.familie-radermacher.ch/linux/ptouch-print.git/tree/src/libptouch.c?id=98541a6f6148633e057a3a6d11e0155d2cb5438b
- Newer initialization and finalize commands: https://git.netm.ch/m/ptouch-print/src/commit/f1c34dd0d4e3bf89851f74a765ba4aca60fdfcc4/src/libptouch.c?display=source
- Column orientation/centering: https://git.familie-radermacher.ch/linux/ptouch-print.git/tree/src/ptouch-print.c?id=f1c34dd0d4e3bf89851f74a765ba4aca60fdfcc4
- Status field conventions: https://thermal-label.github.io/brother-ql/protocol/pt (other PT models; legacy compatibility not hardware verified)
- rusb API: https://docs.rs/rusb/

Baseline PT-2430PC: USB ID 04f9:202d. Interface 0, bulk OUT 02, bulk IN 81. EL mode 04f9:2031 rejected. Other profiles are described below. Status request ESC i S; 32-byte response starts 80 20; error flags bytes 8-9, cassette width byte 10, type byte 11, status type byte 18, phase byte 19 (zero-indexed). Fresh reply type 0 required. Unsupported cassette or device errors block printing. Phase 0 denotes receiving/ready; phase 1 denotes printing. The printer is queried before reset/print; explicit status --initialize is available for idle devices that need initialization first.

Job starts with 100 zero bytes then ESC @ (parser initialization), followed by ESC i R 01. Each column has a 47 10 00 header plus 16 data bytes, centered in the 128-dot head, upper dot in high bit of first byte. Native monochrome black = 1 on wire. Last byte 1A requests print/feed/cut. No PackBits, modern print-information command, or P700 initialization used for this particular model.

A successful write is submission, not proof of printing/cutting. After each submitted copy, read unsolicited status events for up to 60 seconds without sending status requests or resets. Type 01 indicates completion; type 06 with phase type and phase number zero indicates ready to receive. A completion event allows 750 ms for trailing notifications; a ready event allows the loop to proceed. A fresh type 00 status and cassette check are still required before the next copy. Error or power-off events stop the job. No automatic replay. A missing completion event is distinguished from a confirmed completion in the returned JSON. The last copy is also observed. Older firmware notification timing must be checked on hardware.

Status event conventions: https://thermal-label.github.io/brother-ql/protocol/pt ; https://github.com/vowstar/ptouch-rs (protocol and lifecycle reference; see NOTICE). The baseline transport remains unchanged for the PT-2430PC. Other models require their own protocol profile. No firmware modifications.


## Cutting modes

`cut`: init once; raster start and `1B 69 4D 40` before each page; 0C for nonfinal pages, 1A for the last. Preserves 0.3.2 `chain-cut`, reported working by the user. `no-cut`: init once; raster start and `1B 69 4D 40` first page, `1B 69 4D 00` for later pages to explicitly clear the cut flag; 0C for nonfinal pages and 1A for the last page. This changes 0.4.0, whose final 0C left the label inside the machine despite a completion event (confirmed by the user). Both modes now request final feed; for one copy their wire sequences are identical. For multiple copies, final detachment with the later pre-cut flag cleared is expected but unverified on this hardware. If needed, use physical Feed & Cut when idle. The cutter is synchronized by printer firmware, not timed by the host. Very short artwork may defeat pre-cut. No half-cut support; use only cutter-safe tape. Both modes retain the lock, completion/idle wait and fresh status/cassette check before each next page. If a chained page does not emit a recognized event, abort without sending another page; no timeout-based auto-retry or final cut.

All USB writes are captured with accepted byte count and exact bytes in the API journal. Failed writes record the attempted bytes and unknown accepted count. Reads record bytes and timeouts. The log does not change the proven transfer framing, and does not guarantee a physical cut.

## Model discovery and experimental profiles

`src/printer.rs` contains USB IDs and model capabilities. Discovery reads
only USB descriptors, lists unknown Brother devices as unsupported, and
never claims a device or sends printer commands. The connection path
requires exactly one recognized device and validates the existing bulk
endpoint layout. Status reports the actual model and tape width. Printing
on experimental profiles requires DRUCKWERK_EXPERIMENTAL=1 and one copy.

The PT-2700 and PT-2730 use the baseline uncompressed raster framing.
The latter omits the pre-cut command; upstream reports a possible padding
quirk. PT-P700 and PT-P750W require PackBits mode (4D 02) and a raster-mode
switch (1B 69 61 01). The driver reads a possible 32-byte acknowledgement,
then sends lossless literal-run PackBits raster columns. The PT-P750W
profile uses the base-resolution raster path and omits the pre-cut command.
All new profiles request final feed with 1A. None has been tested with
DRUCKWERK hardware; margins, resolution, completion events and cutter
behavior must be verified before removing the experimental restriction.
PT-1230PC is excluded because its manual cutter and actual 64-dot print
height require a dedicated geometry and feed policy. Higher-resolution
and modern page-information/chaining variants remain unsupported.