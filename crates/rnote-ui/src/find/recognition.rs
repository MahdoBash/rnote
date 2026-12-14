// SPDX-License-Identifier: GPL-3.0-or-later
//! Background-only page recognition. No notebook files, temporary images or
//! queries are passed on the command line. The children only read their stdin.
use super::matching::{Bounds, Words};
use rnote_engine::{engine::StrokeContent, strokes::Stroke};
use std::{io::{Read, Write}, process::{Command, Stdio}, sync::{Arc, atomic::{AtomicBool,Ordering},mpsc}, time::{Duration,Instant}};

pub struct Scan {
    pub pages: mpsc::Receiver<(Vec<Words>, bool, bool)>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Scan {
    fn drop(&mut self) { self.cancelled.store(true, Ordering::Relaxed); }
}

fn run(mut cmd: Command, input: Vec<u8>, cancelled: &AtomicBool) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    if cancelled.load(Ordering::Relaxed) { return None; }
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut writer = child.stdin.take()?;
    let reader = child.stdout.take()?;
    let start = Instant::now();
    std::thread::scope(|s| {
        let send = s.spawn(move || writer.write_all(&input));
        let recv = s.spawn(move || {
            let mut out = String::new();
            reader.take(16 * 1024 * 1024).read_to_string(&mut out).map(|_|out)
        });
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() { return None; }
                    send.join().ok()?.ok()?;
                    return recv.join().ok()?.ok();
                }
                Ok(None) if !cancelled.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(75) =>
                    std::thread::sleep(Duration::from_millis(45)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
    })
}

fn box_at(cols: &[&str], x: f64, y: f64, scale: f64) -> Option<Bounds> {
    let parse = |i: usize| cols.get(i)?.parse::<f64>().ok().filter(|v| v.is_finite());
    let left = x + parse(0)? / scale;
    let top = y + parse(1)? / scale;
    Some([left, top, left + parse(2)?.max(1.) / scale, top + parse(3)?.max(1.) / scale])
}

fn ink(page: &StrokeContent, cancelled: &AtomicBool) -> Option<Words> {
    let origin = page.bounds()?.mins;
    let mut bytes = Vec::new();
    for item in &page.strokes {
        let Stroke::BrushStroke(brush) = item.stroke.as_ref() else { continue };
        let points = brush.path.clone().into_elements();
        write!(bytes, "{}", points.len()).ok()?;
        for point in points {
            let p = point.pos - origin;
            write!(bytes, " {:.3} {:.3}", p.x, p.y).ok()?;
        }
        bytes.push(b'\n');
    }
    let dir = std::env::current_exe().ok()?.parent()?.join("search");
    let data = run(Command::new(dir.join("ink-reader.exe")), bytes, cancelled)?;
    let words: Vec<_> = data.lines().filter_map(|line| {
        let fields: Vec<_> = line.split('\t').collect();
        if fields.len() < 5 { return None; }
        Some((box_at(&fields,origin.x,origin.y,1.)?, fields[4..].iter().map(|s|s.to_string()).collect()))
    }).collect();
    (!words.is_empty()).then(||Words::new(words))
}

fn ocr(page: &StrokeContent, handwritten: bool, cancelled: &AtomicBool) -> Option<Words> {
    let bounds = page.bounds()?;
    let size = bounds.extents();
    if !size.is_finite() || size.x <= 0. || size.y <= 0. { return None; }
    let scale = (2700.0 / size.x.max(size.y)).min(3.);
    let (width,height) = ((size.x*scale).ceil() as i32,(size.y*scale).ceil() as i32);
    let surface = cairo::ImageSurface::create(cairo::Format::Rgb24, width, height).ok()?;
    let cx = cairo::Context::new(&surface).ok()?;
    cx.set_source_rgb(1.,1.,1.);
    cx.paint().ok()?;
    cx.scale(scale,scale);
    cx.translate(-bounds.mins.x,-bounds.mins.y);
    page.draw_to_cairo(&cx,false,false,true,0.,scale).ok()?;
    drop(cx);
    let mut png = Vec::new();
    surface.write_to_png(&mut png).ok()?;
    let dir = std::env::current_exe().ok()?.parent()?.join("search");
    let mut cmd = Command::new(dir.join("tesseract.exe"));
    cmd.env("OMP_THREAD_LIMIT","1")
        .args(["stdin","stdout","--tessdata-dir"]).arg(dir.join("tessdata"))
        .args(["-l","eng+ara","--psm",if handwritten {"11"} else {"3"},
               "--dpi","220","-c","tessedit_create_tsv=1"]);
    let data = run(cmd, png, cancelled)?;
    let words = data.lines().filter_map(|line| {
        let fields: Vec<_> = line.splitn(12,'\t').collect();
        if fields.len()!=12 || fields[0]!="5" || fields[11].trim().is_empty() {return None;}
        let b = box_at(&fields[6..], bounds.mins.x, bounds.mins.y,scale)?;
        Some((b, vec![fields[11].to_owned()]))
    }).collect();
    Some(Words::new(words))
}

pub fn start(pages: Vec<StrokeContent>) -> Scan {
    let (tx,rx) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    let stop = cancelled.clone();
    std::thread::spawn(move || {
        for page in pages {
            if stop.load(Ordering::Relaxed) { break; }
            let mut groups = Vec::new();
            let mut fallback = false;
            let mut failed = false;
            // Recognize the original pen trajectories separately so writing
            // on top of a printed handout does not obscure its text.
            for handwritten in [true, false] {
                let mut layer = page.clone();
                layer.strokes.retain(|s| match s.stroke.as_ref() {
                    Stroke::BrushStroke(_) => handwritten,
                    Stroke::VectorImage(_) | Stroke::BitmapImage(_) => !handwritten,
                    _ => false,
                });
                if layer.strokes.is_empty() { continue; }
                if handwritten {
                    if let Some(words) = ink(&layer, &stop) {
                        groups.push(words);
                        continue;
                    }
                    fallback = true;
                }
                if let Some(words) = ocr(&layer, handwritten, &stop) {
                    groups.push(words);
                } else {
                    failed = true;
                }
            }
            if tx.send((groups,fallback,failed)).is_err() { break; }
        }
    });
    Scan { pages:rx, cancelled }
}
