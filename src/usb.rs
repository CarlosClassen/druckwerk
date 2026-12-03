//! Native model-aware P-touch USB transport. See PROTOCOL.md and NOTICE.
//! Protocol research: Dominic Radermacher and ptouch-print contributors;
//! Huang Rui and ptouch-rs contributors; thermal-label protocol notes.
//! Upstream ptouch-print libptouch.c: Copyright (C) 2013-2025 Dominic Radermacher.
//! SPDX-License-Identifier: GPL-3.0-only
use crate::log;
use crate::printer::{self, Profile, RasterMode, VID};
use crate::render::{self, Raster};
use anyhow::{anyhow, bail, ensure, Context, Result};
use rusb::{DeviceHandle, GlobalContext, TransferType};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
const OUT: u8 = 0x02;
const IN: u8 = 0x81;
fn lock() -> Result<File> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(
                std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .unwrap_or_default(),
            )
            .join(".cache/druckwerk")
        });
    fs::create_dir_all(&dir)?;
    let f = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(dir.join("druckwerk-usb.lock"))?;
    fs2::FileExt::try_lock_exclusive(&f).context("Another DRUCKWERK job is using USB")?;
    Ok(f)
}
// Discovery reads USB descriptors only; no claim or printer commands.
pub fn discover() -> Result<Value> {
    let list = rusb::devices()?;
    let mut found = Vec::new();
    for d in list.iter() {
        let Ok(desc) = d.device_descriptor() else {
            continue;
        };
        if desc.vendor_id() != VID {
            continue;
        }
        let pid = desc.product_id();
        let mut item=printer::profile(pid).map(Profile::json).unwrap_or_else(||json!({
            "model":printer::name(pid),"usb_id":format!("04f9:{pid:04x}"),
            "support":if printer::lite(pid){"editor-lite"}else{"unsupported"},"print_enabled":false
        }));
        item["bus"] = json!(d.bus_number());
        item["address"] = json!(d.address());
        found.push(item);
    }
    Ok(json!({"devices":found,"profiles":printer::catalog()}))
}
struct Connection {
    h: DeviceHandle<GlobalContext>,
    profile: &'static Profile,
}
impl Connection {
    fn connect() -> Result<Self> {
        let list = rusb::devices()?;
        let mut found = vec![];
        let mut other = vec![];
        for d in list.iter() {
            let Ok(desc) = d.device_descriptor() else {
                continue;
            };
            if desc.vendor_id() != VID {
                continue;
            }
            let pid = desc.product_id();
            if let Some(p) = printer::profile(pid) {
                found.push((d, p));
            } else {
                other.push(format!("{} (04f9:{pid:04x})", printer::name(pid)));
            }
        }
        if found.is_empty() {
            bail!("No supported full-mode P-touch found. Check power, USB and Editor Lite mode. Other Brother devices: {}. Run druckwerk printers for discovery.",if other.is_empty(){"none".into()}else{other.join(", ")});
        }
        ensure!(
            found.len() == 1,
            "Multiple recognized P-touch printers found; connect only the intended device"
        );
        let (d, profile) = &found[0];
        let h = d
            .open()
            .context("Cannot open printer; close Brother software and check USB permissions")?;
        if h.active_configuration()? == 0 {
            h.set_active_configuration(1)?;
        }
        let cfg = d.active_config_descriptor()?;
        let mut endpoints = vec![];
        for i in cfg.interfaces() {
            if i.number() == 0 {
                for alt in i.descriptors() {
                    if alt.setting_number() == 0 {
                        for ep in alt.endpoint_descriptors() {
                            if ep.transfer_type() == TransferType::Bulk {
                                endpoints.push(ep.address());
                            }
                        }
                    }
                }
            }
        }
        ensure!(
            endpoints.contains(&IN) && endpoints.contains(&OUT),
            "Unexpected USB endpoints; refusing to print"
        );
        #[cfg(target_os = "linux")]
        {
            h.set_auto_detach_kernel_driver(true)?;
        }
        h.claim_interface(0)
            .context("Cannot claim printer interface; close other printing software")?;
        Ok(Self {
            h,
            profile: *profile,
        })
    }
    // Modern devices acknowledge the switch to raster mode. Consume that
    // response before raster submission, never silently swallow an error frame.
    fn raster_start(&self) -> Result<()> {
        match self.profile.mode {
            RasterMode::Legacy => self.write(b"\x1biR\x01"),
            RasterMode::PackBitsModern => {
                self.write(b"M\x02")?;
                self.write(b"\x1bia\x01")?;
                let end = Instant::now() + Duration::from_secs(2);
                let mut pending = Vec::new();
                while Instant::now() < end {
                    let mut b = [0u8; 32];
                    let left = end
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(250))
                        .max(Duration::from_millis(1));
                    match self.h.read_bulk(IN, &mut b, left) {
                        Ok(n) => {
                            log::event(
                                "wire",
                                "USB",
                                format!("IN 81 {n} bytes [{}]", hex(&b[..n])),
                            );
                            if let Some(frame) = append_status_chunk(&mut pending, &b[..n])? {
                                let s = parse_status(&frame)?;
                                ensure!(
                                    s.phase == 0 && s.phase_number == 0,
                                    "Printer busy after raster-mode switch"
                                );
                                return Ok(());
                            }
                            if n == 0 {
                                thread::sleep(Duration::from_millis(50));
                            }
                        }
                        Err(rusb::Error::Timeout) => {}
                        Err(e) => return Err(e).context("Raster mode acknowledgement"),
                    }
                }
                // Some firmware does not send an acknowledgement. Do not ignore a partial frame.
                ensure!(pending.is_empty(), "Incomplete raster-mode acknowledgement");
                log::event(
                    "info",
                    "USB",
                    "No raster-mode acknowledgement; proceeding with experimental profile",
                );
                Ok(())
            }
        }
    }
    fn write(&self, data: &[u8]) -> Result<()> {
        let result = self.h.write_bulk(OUT, data, Duration::from_secs(10));
        match result {
            Ok(n) => {
                log::event(
                    "wire",
                    "USB",
                    format!(
                        "OUT 02 {n}/{} bytes [{}]",
                        data.len(),
                        hex(&data[..n.min(data.len())])
                    ),
                );
                ensure!(n == data.len(), "Short USB write: {n}/{}", data.len());
                Ok(())
            }
            Err(e) => {
                log::event(
                    "error",
                    "USB",
                    format!(
                        "OUT 02 failed: {e}; attempted [{}]; accepted byte count unknown",
                        hex(data)
                    ),
                );
                Err(e.into())
            }
        }
    }
    fn init(&self) -> Result<()> {
        let mut b = vec![0; 100];
        b.extend_from_slice(b"\x1b@");
        self.write(&b)
    }
    fn status(&self) -> Result<Status> {
        log::event("info", "USB", "Request status (ESC i S)");
        self.write(b"\x1biS")?;
        let end = Instant::now() + Duration::from_secs(5);
        let mut pending = Vec::with_capacity(32);
        let mut reads = 0usize;
        let mut empty = 0usize;
        let mut notifications = 0usize;
        // Older P-touch firmware can return a successful zero-length transfer
        // before its status is available. Give it time and keep polling.
        thread::sleep(Duration::from_millis(100));
        while Instant::now() < end {
            let mut b = [0u8; 32];
            let remaining = end
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1));
            let n = match self.h.read_bulk(IN, &mut b, remaining) {
                Ok(n) => n,
                Err(rusb::Error::Timeout) => {
                    log::event("wire", "USB", "IN 81 timed out");
                    break;
                }
                Err(e) => {
                    return Err(e).with_context(|| {
                        format!(
                            "USB status read failed after {reads} reads; partial [{}]",
                            hex(&pending)
                        )
                    })
                }
            };
            reads += 1;
            log::event("wire", "USB", format!("IN 81 {n} bytes [{}]", hex(&b[..n])));
            if n == 0 {
                empty += 1;
                thread::sleep(Duration::from_millis(100));
                continue;
            }
            if let Some(frame) = append_status_chunk(&mut pending, &b[..n])? {
                let s = parse_status(&frame)?;
                if s.kind == 0 {
                    log::event(
                        "info",
                        "USB",
                        format!(
                            "Status: {} mm, phase {}/{}",
                            s.width, s.phase, s.phase_number
                        ),
                    );
                    return Ok(s);
                }
                notifications += 1;
                log::event(
                    "info",
                    "USB",
                    format!(
                        "Unsolicited status type {:02x}, phase {:02x}",
                        s.kind, s.phase
                    ),
                );
            }
        }
        bail!("No fresh 32-byte status reply within 5 seconds ({reads} reads, {empty} empty, {notifications} notifications, {} partial bytes [{}]); set DRUCKWERK_USB_TRACE=1 for diagnostics",pending.len(),hex(&pending))
    }
    // A print sends unsolicited events. Reading them must not send a new
    // status command (ESC i S) while the printer is processing raster data.
    fn wait_for_output(&self) -> Result<bool> {
        let end = Instant::now() + Duration::from_secs(60);
        let mut pending = Vec::with_capacity(32);
        let mut last = String::from("none");
        let mut completion = false;
        let mut completed_at: Option<Instant> = None;
        while Instant::now() < end {
            // Older firmware may report completion without a separate idle event.
            // Give trailing notifications a chance to arrive before returning.
            if completed_at.is_some_and(|t| t.elapsed() >= Duration::from_millis(750))
                && pending.is_empty()
            {
                return Ok(completion);
            }
            let mut b = [0u8; 32];
            let remaining = end
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(250))
                .max(Duration::from_millis(1));
            let n = match self.h.read_bulk(IN, &mut b, remaining) {
                Ok(n) => n,
                Err(rusb::Error::Timeout) => {
                    log::event("wire", "USB", "IN 81 timed out");
                    continue;
                }
                Err(e) => return Err(e).context("USB read while waiting for print completion"),
            };
            log::event("wire", "USB", format!("IN 81 {n} bytes [{}]", hex(&b[..n])));
            if n == 0 {
                thread::sleep(Duration::from_millis(50));
                continue;
            }
            if let Some(frame) = append_status_chunk(&mut pending, &b[..n])? {
                let event = parse_status(&frame)?;
                last = format!(
                    "type {:02x}, phase {:02x}/{:04x}",
                    event.kind, event.phase, event.phase_number
                );
                log::event("info", "USB", format!("Print event: {last}"));
                match output_event(&event) {
                    OutputEvent::Completed => {
                        completion = true;
                        completed_at = Some(Instant::now());
                    }
                    OutputEvent::Idle => return Ok(completion),
                    OutputEvent::Other => {}
                }
            }
        }
        bail!("No completion or idle notification within 60 seconds (last event: {last}; partial [{}]). Inspect the physical label; do not automatically retry.",hex(&pending))
    }

    fn ready(&self) -> Result<Status> {
        let s = self.status()?;
        ensure!(
            s.phase == 0 && s.phase_number == 0,
            "Printer busy; inspect output before retrying"
        );
        Ok(s)
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.h.release_interface(0);
    }
}
#[derive(Debug)]
struct Status {
    width: f64,
    max: usize,
    media: u8,
    kind: u8,
    phase: u8,
    phase_number: u16,
    raw: String,
}
impl Status {
    fn json(&self, profile: &Profile) -> Value {
        let media = match self.media {
            1 => "laminated",
            3 => "non-laminated",
            4 => "fabric",
            0x13 | 0x14 => "flexible ID",
            _ => "other",
        };
        json!({"model":profile.name,"backend":"native-rust-usb","usb_id":format!("04f9:{:04x}",profile.pid),"support":if profile.tested{"hardware-tested"}else{"experimental"},"print_enabled":profile.tested||printer::experimental_enabled(),"max_copies":if profile.tested{20}else{1},"precut_supported":profile.precut,"dpi":180,"head_dots":128,"tape_mm":self.width,"max_dots":self.max,"media_type":media,"media_type_code":self.media,"status_type":self.kind,"phase":self.phase,"phase_number":self.phase_number,"raw":self.raw})
    }
}
// Strict frame assembly: accept empty reads and a split frame, but never
// reinterpret an unknown header or silently discard arbitrary bytes.
fn hex(b: &[u8]) -> String {
    b.iter()
        .map(|x| format!("{x:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}
fn append_status_chunk(pending: &mut Vec<u8>, chunk: &[u8]) -> Result<Option<[u8; 32]>> {
    pending.extend_from_slice(chunk);
    ensure!(
        pending.len() <= 32,
        "USB status exceeds 32 bytes ({} bytes): [{}]",
        pending.len(),
        hex(pending)
    );
    if pending.len() >= 2 {
        ensure!(
            pending[..2] == [0x80, 0x20],
            "Unexpected USB status header ({} bytes): [{}]",
            pending.len(),
            hex(pending)
        );
    }
    if pending.len() != 32 {
        return Ok(None);
    }
    let mut frame = [0u8; 32];
    frame.copy_from_slice(pending);
    pending.clear();
    Ok(Some(frame))
}
fn parse_status(b: &[u8]) -> Result<Status> {
    ensure!(
        b.len() == 32 && b[..2] == [0x80, 0x20],
        "Invalid status response ({} bytes): [{}]",
        b.len(),
        hex(b)
    );
    let raw = hex(b);
    ensure!(
        b[8] == 0 && b[9] == 0 && b[18] != 2 && b[18] != 4,
        "Printer error flags {:02x}/{:02x}: {raw}",
        b[8],
        b[9]
    );
    let w = if b[10] == 4 { 3.5 } else { b[10] as f64 };
    let max = if b[18] == 0 {
        ensure!(b[11] != 0 && b[11] != 255, "No cassette detected");
        render::tape(w).context("No supported cassette detected")?.0
    } else {
        render::tape(w).map(|v| v.0).unwrap_or(0)
    };
    Ok(Status {
        width: w,
        max,
        media: b[11],
        kind: b[18],
        phase: b[19],
        phase_number: u16::from_be_bytes([b[20], b[21]]),
        raw,
    })
}
#[derive(Debug, PartialEq, Eq)]
enum OutputEvent {
    Completed,
    Idle,
    Other,
}
fn output_event(s: &Status) -> OutputEvent {
    match (s.kind, s.phase, s.phase_number) {
        (1, _, _) => OutputEvent::Completed,
        (6, 0, 0) => OutputEvent::Idle,
        _ => OutputEvent::Other,
    }
}

fn packets(a: &Raster) -> Result<Vec<[u8; 19]>> {
    ensure!(
        (1..=128).contains(&a.h) && (1..=2126).contains(&a.w),
        "Raster dimensions out of range"
    );
    let top = 64 - (a.h + 1) / 2;
    let mut out = Vec::with_capacity(a.w);
    for x in 0..a.w {
        let mut col = [0; 19];
        col[..3].copy_from_slice(b"G\x10\x00");
        for y in 0..a.h {
            if a.get(x, y) == 0 {
                let k = top + y;
                col[3 + k / 8] |= 128 >> (k % 8);
            }
        }
        out.push(col);
    }
    Ok(out)
}
// PackBits literal runs are legal PackBits packets; no lossy transformation.
fn wire_packets(a: &Raster, mode: RasterMode) -> Result<Vec<Vec<u8>>> {
    Ok(packets(a)?
        .into_iter()
        .map(|col| match mode {
            RasterMode::Legacy => col.to_vec(),
            RasterMode::PackBitsModern => {
                let mut p = vec![0x47, 17, 0, 15];
                p.extend_from_slice(&col[3..]);
                p
            }
        })
        .collect())
}
pub fn status(init: bool) -> Result<Value> {
    let _lock = lock()?;
    let c = Connection::connect()?;
    if init {
        c.init()?;
    }
    Ok(c.status()?.json(c.profile))
}
fn check(s: &Status, width: f64, height: usize) -> Result<()> {
    ensure!(
        s.kind == 0,
        "A fresh status reply is required for cassette validation"
    );
    ensure!(
        s.width == width,
        "Wrong cassette: installed {} mm, selected {width} mm. No print sent for this copy.",
        s.width
    );
    ensure!(
        s.max >= height,
        "Only {} printable dots; artwork needs {height}",
        s.max
    );
    Ok(())
}
/// CUT preserves the hardware-tested chain path. NO CUT suppresses intermediate cuts, but finishes with feed/eject.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Deserialize,
    serde::Serialize,
    clap::ValueEnum,
)]
#[serde(rename_all = "kebab-case")]
pub enum CutMode {
    #[default]
    #[serde(alias = "chain-cut")]
    #[value(alias = "chain-cut")]
    Cut,
    NoCut,
}
#[derive(Debug, PartialEq, Eq)]
struct PagePlan {
    initialize: bool,
    precut: bool,
    end: u8,
}
fn page_plan(mode: CutMode, index: u8, copies: u8) -> PagePlan {
    PagePlan {
        initialize: index == 0,
        precut: mode == CutMode::Cut || index == 0,
        end: if index + 1 == copies { 0x1a } else { 0x0c },
    }
}
pub fn cut_plan(mode: CutMode, copies: u8) -> Result<Value> {
    ensure!((1..=20).contains(&copies), "Copies must be 1-20");
    Ok(json!((0..copies).map(|i|{let p=page_plan(mode,i,copies);json!({"copy":i+1,"initialize":p.initialize,"precut":p.precut,"finish":if p.end==0x1a{"feed-cut"}else{"chain"}})}).collect::<Vec<_>>()))
}
pub fn print(a: &Raster, mut meta: Value, copies: u8, cut: CutMode) -> Result<Value> {
    ensure!((1..=20).contains(&copies), "Copies must be 1-20");
    let plan = cut_plan(cut, copies)?;
    let width = meta["tape_mm"]
        .as_f64()
        .ok_or_else(|| anyhow!("Missing tape metadata"))?;
    let _lock = lock()?;
    log::event("info", "USB", "Exclusive printer lock acquired");
    let c = Connection::connect()?;
    let profile = c.profile;
    ensure!(
        profile.tested || printer::experimental_enabled(),
        "{} is experimental; set DRUCKWERK_EXPERIMENTAL=1 to enable test printing",
        profile.name
    );
    ensure!(profile.tested || copies==1,"Experimental profiles currently allow one copy per job; chained cuts require hardware validation");
    let cols = wire_packets(a, profile.mode)?;
    log::event(
        "info",
        "USB",
        format!(
            "Connected {} / 04f9:{:04x} / {:?}",
            profile.name, profile.pid, profile.mode
        ),
    );
    let mut completed = 0u8;
    for i in 0..copies {
        let s=c.ready().with_context(||format!("{i} prior job(s) submitted; {completed} completion notification(s) received. No new copy sent"))?;
        check(&s, width, a.h).with_context(|| {
            format!("{i} prior job(s) submitted; {completed} completion notification(s) received")
        })?;
        let p = page_plan(cut, i, copies);
        log::event(
            "info",
            "USB",
            format!(
                "Copy {}/{}: cut={cut:?}, init={}, precut={}, end={:02x}",
                i + 1,
                copies,
                p.initialize,
                p.precut && profile.precut,
                p.end
            ),
        );
        let result = (|| -> Result<()> {
            // Do not reset the parser between pages of a chain.
            if p.initialize {
                c.init()?;
            }
            c.raster_start()?;
            if profile.precut {
                if p.precut {
                    c.write(b"\x1biM\x40")?;
                } else {
                    c.write(b"\x1biM\x00")?;
                }
            }
            log::event(
                "info",
                "USB",
                format!(
                    "Sending {} raster columns / {} bytes",
                    cols.len(),
                    cols.iter().map(Vec::len).sum::<usize>()
                ),
            );
            for col in &cols {
                c.write(col)?;
            }
            c.write(&[p.end])?;
            log::event(
                "info",
                "USB",
                format!("Copy {} submitted; waiting for printer", i + 1),
            );
            Ok(())
        })();
        result.with_context(||format!("Copy {}: print state unknown, {i} previous job(s) submitted. Inspect output before retrying.",i+1))?;
        // Wait even for the last copy, while retaining the exclusive USB lock.
        if c.wait_for_output().with_context(||format!("Copy {} submitted; {completed} previous completion notification(s). No further copy sent. Inspect output before retrying.",i+1))?{completed+=1;}
        log::event(
            "info",
            "USB",
            format!("Copy {} completion/idle observed", i + 1),
        );
        if i + 1 < copies {
            thread::sleep(Duration::from_millis(250));
        }
    }
    meta["status"] = json!(if completed == copies {
        "completed"
    } else {
        "ready_after_submission"
    });
    meta["backend"] = json!("native-rust-usb");
    meta["cut_mode"] = json!(cut);
    meta["model"] = json!(profile.name);
    meta["usb_id"] = json!(format!("04f9:{:04x}", profile.pid));
    meta["support"] = json!(if profile.tested {
        "hardware-tested"
    } else {
        "experimental"
    });
    meta["precut_supported"] = json!(profile.precut);
    meta["cut_plan"] = plan;
    if !profile.precut {
        if let Some(pages) = meta["cut_plan"].as_array_mut() {
            for page in pages {
                page["precut"] = json!(false);
            }
        }
    }
    meta["copies"] = json!(copies);
    meta["completion_notifications"] = json!(completed);
    meta["strip_attached"] = json!(false);
    meta["final_feed_requested"] = json!(true);
    meta["intermediate_cuts_requested"] = json!(cut == CutMode::Cut);
    log::event(
        "info",
        "USB",
        format!("Batch finished: {completed}/{copies} completion notifications; cut={cut:?}"),
    );
    Ok(meta)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raster_golden() {
        let mut a = Raster::new(3, 76);
        a.set(0, 0, 0);
        a.set(1, 75, 0);
        let p = packets(&a).unwrap();
        assert_eq!(p[0][6], 0x20);
        assert_eq!(p[1][15], 4);
        assert!(p[2][3..].iter().all(|&b| b == 0));
    }
    #[test]
    fn cassette() {
        let mut b = [0; 32];
        b[..2].copy_from_slice(&[0x80, 0x20]);
        b[10] = 9;
        b[11] = 0x14;
        let s = parse_status(&b).unwrap();
        assert!(check(&s, 12., 76).is_err());
        assert!(check(&s, 9., 52).is_ok());
        b[8] = 1;
        assert!(parse_status(&b).is_err());
    }
}

#[cfg(test)]
mod status_transport_tests {
    use super::*;
    #[test]
    fn empty_and_split_status() {
        let mut p = Vec::new();
        let mut b = [0u8; 32];
        b[..2].copy_from_slice(&[0x80, 0x20]);
        b[10] = 12;
        b[11] = 1;
        assert!(append_status_chunk(&mut p, &[]).unwrap().is_none());
        assert!(append_status_chunk(&mut p, &b[..16]).unwrap().is_none());
        assert!(append_status_chunk(&mut p, &[]).unwrap().is_none());
        let frame = append_status_chunk(&mut p, &b[16..]).unwrap().unwrap();
        assert_eq!(frame, b);
        assert_eq!(parse_status(&frame).unwrap().width, 12.0);
        assert!(p.is_empty());
    }
    #[test]
    fn rejects_invalid_header_and_excess_bytes() {
        let mut p = Vec::new();
        assert!(append_status_chunk(&mut p, &[0x00, 0x20]).is_err());
        p.clear();
        let mut b = [0u8; 33];
        b[..2].copy_from_slice(&[0x80, 0x20]);
        assert!(append_status_chunk(&mut p, &b).is_err());
    }
    #[test]
    fn complete_frame_and_single_byte_header() {
        let mut p = Vec::new();
        let mut b = [0u8; 32];
        b[..2].copy_from_slice(&[0x80, 0x20]);
        assert_eq!(append_status_chunk(&mut p, &b).unwrap(), Some(b));
        assert!(append_status_chunk(&mut p, &b[..1]).unwrap().is_none());
        assert_eq!(append_status_chunk(&mut p, &b[1..]).unwrap(), Some(b));
    }
}

#[cfg(test)]
mod print_lifecycle_tests {
    use super::*;
    fn event(kind: u8, phase: u8, num: u16) -> [u8; 32] {
        let mut b = [0u8; 32];
        b[..2].copy_from_slice(&[0x80, 0x20]);
        b[10] = 12;
        b[11] = 1;
        b[18] = kind;
        b[19] = phase;
        b[20..22].copy_from_slice(&num.to_be_bytes());
        b
    }
    #[test]
    fn distinguishes_print_events() {
        assert_eq!(
            output_event(&parse_status(&event(1, 1, 0)).unwrap()),
            OutputEvent::Completed
        );
        assert_eq!(
            output_event(&parse_status(&event(6, 0, 0)).unwrap()),
            OutputEvent::Idle
        );
        for (k, p, n) in [(0, 0, 0), (5, 0, 0), (6, 1, 0), (6, 0, 1)] {
            assert_eq!(
                output_event(&parse_status(&event(k, p, n)).unwrap()),
                OutputEvent::Other
            );
        }
    }
    #[test]
    fn errors_and_power_off_stop_job() {
        assert!(parse_status(&event(2, 0, 0)).is_err());
        assert!(parse_status(&event(4, 0, 0)).is_err());
        let mut b = event(1, 0, 0);
        b[9] = 16;
        assert!(parse_status(&b).is_err());
        let mut b = event(1, 0, 0);
        b[10] = 0;
        b[11] = 0;
        let s = parse_status(&b).unwrap();
        assert_eq!(output_event(&s), OutputEvent::Completed);
        assert!(check(&s, 12., 64).is_err());
        b[18] = 0;
        assert!(parse_status(&b).is_err());
    }
}

#[cfg(test)]
mod cut_tests {
    use super::*;
    #[test]
    fn cut_preserves_chain() {
        for i in 0..3 {
            assert_eq!(
                page_plan(CutMode::Cut, i, 3),
                PagePlan {
                    initialize: i == 0,
                    precut: true,
                    end: if i == 2 { 0x1a } else { 0x0c }
                }
            );
        }
    }
    #[test]
    fn no_cut_only_trims_first() {
        for i in 0..3 {
            assert_eq!(
                page_plan(CutMode::NoCut, i, 3),
                PagePlan {
                    initialize: i == 0,
                    precut: i == 0,
                    end: if i == 2 { 0x1a } else { 0x0c }
                }
            );
        }
        assert_eq!(
            page_plan(CutMode::NoCut, 0, 1),
            page_plan(CutMode::Cut, 0, 1)
        );
    }
    #[test]
    fn cut_modes_and_limits() {
        assert_eq!(
            page_plan(CutMode::Cut, 0, 1),
            PagePlan {
                initialize: true,
                precut: true,
                end: 0x1a
            }
        );
        assert!(cut_plan(CutMode::Cut, 0).is_err());
        assert!(cut_plan(CutMode::NoCut, 21).is_err());
        assert_eq!(
            serde_json::from_str::<CutMode>("\"chain-cut\"").unwrap(),
            CutMode::Cut
        );
        assert!(serde_json::from_str::<CutMode>("\"strip\"").is_err());
    }
}

#[cfg(test)]
mod model_wire_tests {
    use super::*;
    #[test]
    fn legacy_bytes_unchanged_and_packbits_literal_roundtrip() {
        let mut a = Raster::new(3, 76);
        a.set(0, 0, 0);
        a.set(1, 75, 0);
        let legacy = packets(&a).unwrap();
        let raw = wire_packets(&a, RasterMode::Legacy).unwrap();
        let packed = wire_packets(&a, RasterMode::PackBitsModern).unwrap();
        for i in 0..3 {
            assert_eq!(raw[i], legacy[i].to_vec());
            assert_eq!(&packed[i][..4], &[0x47, 17, 0, 15]);
            assert_eq!(&packed[i][4..], &legacy[i][3..]);
        }
    }
    #[test]
    fn real_model_and_cassette_in_status() {
        let mut b = [0u8; 32];
        b[..2].copy_from_slice(&[0x80, 0x20]);
        b[10] = 12;
        b[11] = 1;
        let s = parse_status(&b).unwrap();
        let j = s.json(printer::profile(0x2061).unwrap());
        assert_eq!(j["model"], "PT-P700");
        assert_eq!(j["tape_mm"], 12.0);
        assert_eq!(j["support"], "experimental");
    }
}
