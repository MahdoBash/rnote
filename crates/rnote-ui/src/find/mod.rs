// SPDX-License-Identifier: GPL-3.0-or-later
//! Find in the current canvas. Search results are UI state, never strokes.
mod matching;
mod recognition;

use crate::{RnAppWindow, RnCanvas};
use adw::{prelude::*, subclass::prelude::ObjectSubclassIsExt};
use gtk4::{gdk, gio, glib};
use matching::{Bounds, Folded, Words};
use p2d::{bounding_volume::Aabb, math::Vector2};
use piet::TextLayout;
use rnote_compose::{ext::DAffine2Ext, shapes::Shapeable};
use rnote_engine::strokes::Stroke;
use std::{cell::RefCell,collections::HashSet,rc::Rc,sync::Arc,time::{Duration,Instant}};

struct Index {
    canvas: glib::WeakRef<RnCanvas>,
    revision: u64,
    typed: Vec<(Arc<Stroke>, Folded)>,
    groups: Vec<Words>,
    scan: Option<recognition::Scan>,
    total: usize,
    done: usize,
    fallback: bool,
    failed: bool,
    query: String,
    hits: Vec<Bounds>,
    current: usize,
}

impl Index {
    fn new(canvas: &RnCanvas) -> Self {
        let engine = canvas.engine_ref();
        let mut pages = engine.extract_pages_content(Default::default());
        let mut typed = Vec::new();
        let mut seen = HashSet::new();
        for page in &mut pages {
            page.strokes.retain(|s| match s.stroke.as_ref() {
                Stroke::TextStroke(text) => {
                    if seen.insert(Arc::as_ptr(&s.stroke)) {
                        typed.push((s.stroke.clone(), Folded::new(&text.text)));
                    }
                    false
                }
                Stroke::ShapeStroke(_) => false,
                _ => true,
            });
        }
        pages.retain(|p| !p.strokes.is_empty());
        let total = pages.len();
        Self {
            canvas: canvas.downgrade(), revision: canvas.imp().find_revision.get(),
            typed, total, done:0, groups:vec![], hits:vec![], current:0, query:String::new(),
            fallback:false, failed:false,
            scan: (total > 0).then(||recognition::start(pages)),
        }
    }

    fn valid(&self, canvas:&RnCanvas) -> bool {
        self.canvas.upgrade().as_ref() == Some(canvas) && self.revision == canvas.imp().find_revision.get()
    }

    fn search(&mut self, query: String) {
        self.query = query;
        self.hits.clear();
        if self.query.is_empty() { return; }
        for (stroke, folded) in &self.typed {
            let Stroke::TextStroke(text) = stroke.as_ref() else { continue };
            let mut ranges = folded.ranges(&self.query).peekable();
            if ranges.peek().is_none() { continue; }
            let layout = text.text_style.build_text_layout(&mut piet_cairo::CairoText::new(), text.text.clone()).ok();
            for range in ranges {
                let b = layout.as_ref().and_then(|layout| {
                    layout.rects_for_range(range).into_iter().filter(|r|r.width()>0.).map(|r|
                        text.affine.transform_aabb(Aabb::new(Vector2::new(r.x0,r.y0),Vector2::new(r.x1,r.y1))))
                        .next()
                }).unwrap_or_else(||text.bounds());
                self.hits.push([b.mins.x,b.mins.y,b.maxs.x,b.maxs.y]);
            }
        }
        for group in &self.groups { self.hits.extend(group.matches(&self.query)); }
    }

    fn poll(&mut self) -> bool {
        let Some(scan) = &self.scan else { return false };
        let before = self.done;
        while let Ok((groups, fallback, failed)) = scan.pages.try_recv() {
            self.done += 1;
            self.fallback |= fallback;
            self.failed |= failed;
            for group in groups {
                self.hits.extend(group.matches(&self.query));
                self.groups.push(group);
            }
        }
        if self.done == self.total { self.scan = None; }
        before != self.done
    }

    fn sort_hits(&mut self, previous: Option<Bounds>) {
        self.hits.sort_by(|a,b| a[1].total_cmp(&b[1]).then_with(||a[0].total_cmp(&b[0])));
        self.hits.dedup();
        self.current = previous.and_then(|b| self.hits.iter().position(|p| *p==b)).unwrap_or(0);
    }
}

impl Drop for Index {
    fn drop(&mut self) {
        if let Some(canvas) = self.canvas.upgrade() {
            canvas.imp().find_mark.set(None);
            canvas.queue_draw();
        }
    }
}

struct Find {
    window: glib::WeakRef<RnAppWindow>,
    row: gtk4::Box,
    entry: gtk4::SearchEntry,
    count: gtk4::Label,
    progress: gtk4::Label,
    previous: gtk4::Button,
    next: gtk4::Button,
    index: RefCell<Option<Index>>,
    edit: RefCell<Option<Instant>>,
}

impl Find {
    fn close(&self) {
        self.row.set_visible(false);
        if let Some(index) = self.index.borrow().as_ref() {
            if let Some(canvas) = index.canvas.upgrade() {
                canvas.imp().find_mark.set(None);
                canvas.queue_draw();
            }
        }
        self.index.borrow_mut().take();
        if let Some(canvas) = self.window.upgrade().and_then(|w|w.active_tab_canvas()) {
            canvas.grab_focus();
        }
    }

    fn open(self: &Rc<Self>) {
        if !self.row.is_visible() {
            self.row.set_visible(true);
            self.refresh(0, true);
            let weak = Rc::downgrade(self);
            glib::timeout_add_local(Duration::from_millis(140), move || {
                let Some(find) = weak.upgrade() else { return glib::ControlFlow::Break };
                if !find.row.is_visible() { return glib::ControlFlow::Break; }
                find.refresh(0, false);
                glib::ControlFlow::Continue
            });
        }
        self.entry.grab_focus();
        self.entry.select_region(0,-1);
    }

    fn refresh(&self, step: isize, force: bool) {
        if !self.row.is_visible() {return}
        let Some(window) = self.window.upgrade() else {return};
        let Some(canvas) = window.active_tab_canvas() else {self.close();return};
        let mut cache = self.index.borrow_mut();
        if cache.as_ref().is_some_and(|index| !index.valid(&canvas)) {
            let edited = cache.as_ref().and_then(|i|i.canvas.upgrade()).as_ref()==Some(&canvas);
            cache.take();
            *self.edit.borrow_mut() = edited.then(Instant::now);
            self.count.set_text("");
            self.progress.set_text("Updating…");
            self.next.set_sensitive(false);
            self.previous.set_sensitive(false);
        }
        if !force && self.edit.borrow().is_some_and(|t| t.elapsed()<Duration::from_millis(550)) { return; }
        self.edit.borrow_mut().take();
        let fresh = cache.is_none();
        let index = cache.get_or_insert_with(||Index::new(&canvas));
        let query = Folded::query(self.entry.text().as_str());
        let changed = query != index.query;
        let old = index.hits.get(index.current).copied();
        if changed {index.search(query);}
        let updated = index.poll();
        if !fresh && !changed && !updated && step==0 && !force { return; }
        if changed || updated {index.sort_hits(if changed { None } else { old });}
        let n = index.hits.len();
        if n>0 {
            index.current = (index.current as isize + step).rem_euclid(n as isize) as usize;
        }
        let hit = index.hits.get(index.current).copied();
        let scanning = index.scan.is_some();
        let label = if index.query.is_empty() || (n==0 && scanning) {String::new()}
            else if n==0 { "No matches".to_owned() }
            else {format!("{} / {n}",index.current+1)};
        self.count.set_text(&label);
        self.previous.set_sensitive(n>0);
        self.next.set_sensitive(n>0);
        let status = if scanning {format!("Scanning {} / {}",index.done+1,index.total)}
            else if index.failed {"Partial scan".into()}
            else if index.fallback {"OCR only".into()}
            else {String::new()};
        self.progress.set_text(&status);
        self.progress.set_tooltip_text(Some(if index.failed {"Some pages could not be recognized."}
            else if index.fallback {"Windows Ink returned no words on some pages. Image OCR was used instead."}
            else {"Recognizing ink and images on this computer."}));
        if std::env::var_os("RNOTE_TRACE_FIND").is_some() {
            eprintln!("Find: matches={n} scanned={}/{} fallback={} failed={} current={}",
                index.done,index.total,index.fallback,index.failed,index.current);
        }
        drop(cache);
        canvas.imp().find_mark.set(hit);
        canvas.queue_draw();
        if let Some([l,t,r,b]) = hit {
            if changed || old.is_none() || step != 0 || force {
                let center = Vector2::new((l+r)*0.5,(t+b)*0.5);
                let offset = {
                    let engine = canvas.engine_ref();
                    engine.camera.offset_for_anchor(center, engine.camera.size()*0.5)
                };
                let flags = canvas.engine_mut().camera_set_offset(offset);
                canvas.emit_handle_widget_flags(flags);
            }
        }
    }
}

pub(crate) fn install(win: &RnAppWindow) {
    let Some(parent) = win.overlays().parent().and_then(|p|p.downcast::<gtk4::Box>().ok()) else {return};
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    row.add_css_class("toolbar");
    row.set_visible(false);
    parent.prepend(&row);
    let entry = gtk4::SearchEntry::new();
    entry.set_placeholder_text(Some("Find in note"));
    entry.set_hexpand(true);
    entry.set_search_delay(120);
    row.append(&entry);
    let count = gtk4::Label::new(None);
    let progress = gtk4::Label::new(None);
    progress.add_css_class("dim-label");
    progress.add_css_class("caption");
    row.append(&count);
    row.append(&progress);
    let button = |icon: &str, tip:&str| {
        let btn = gtk4::Button::from_icon_name(icon);
        btn.set_tooltip_text(Some(tip));
        btn.set_focus_on_click(false);
        row.append(&btn);
        btn
    };
    let previous = button("go-up-symbolic","Previous match (Shift+Enter)");
    let next = button("go-down-symbolic","Next match (Enter)");
    let close = button("window-close-symbolic","Close search (Esc)");
    let find = Rc::new(Find {
        window:win.downgrade(), row, entry, count, progress, previous, next,
        index:RefCell::new(None), edit:RefCell::new(None),
    });
    for (button, step) in [(&find.previous,-1), (&find.next,1)] {
        let weak = Rc::downgrade(&find);
        button.connect_clicked(move |_| if let Some(f)=weak.upgrade() {f.refresh(step,true)});
    }
    let weak = Rc::downgrade(&find);
    close.connect_clicked(move |_| if let Some(f)=weak.upgrade() {f.close()});
    let weak = Rc::downgrade(&find);
    find.entry.connect_search_changed(move |_| if let Some(f)=weak.upgrade() {f.refresh(0,true)});
    let keys = gtk4::EventControllerKey::new();
    keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let weak = Rc::downgrade(&find);
    keys.connect_key_pressed(move |_,key,_,state| {
        let Some(f)=weak.upgrade() else {return glib::Propagation::Proceed};
        match key {
            gdk::Key::Escape => f.close(),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::F3 => {
                let changed = f.index.borrow().as_ref().is_none_or(|i|i.query != Folded::query(f.entry.text().as_str()));
                f.refresh(if changed {0} else if state.contains(gdk::ModifierType::SHIFT_MASK) {-1} else {1}, true);
            }
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    });
    find.entry.add_controller(keys);
    let action = gio::SimpleAction::new("find-in-note",None);
    action.connect_activate(move |_,_|find.open());
    win.add_action(&action);
    win.app().set_accels_for_action("win.find-in-note",&["<Ctrl>f"]);
    let search = gtk4::Button::from_icon_name("system-search-symbolic");
    search.set_tooltip_text(Some("Find in note (Ctrl+F)"));
    search.set_action_name(Some("win.find-in-note"));
    win.main_header().headerbar().pack_end(&search);
}
