use super::*;

impl OpState {
    pub(super) fn queued(&self) -> bool {
        !self.held && (self.launch.is_some() || self.parked.is_some())
    }
}

impl Ops {
    pub(super) fn advance(&mut self) {
        if self.active.is_some() || self.pending.is_empty() {
            return;
        }
        let id = self.pending.remove(0);
        let op = self.ops.iter_mut().find(|o| o.id == id).unwrap();
        self.active = Some(id);
        if let Some(start) = op.launch.take() {
            op.started = Instant::now();
            let _ = start.send(true);
        } else if let Some(wake) = op.parked.take() {
            op.paused.store(false, Ordering::Relaxed);
            let elapsed = op.secs();
            op.stats.resume(elapsed);
            let _ = wake.send(());
        }
    }

    pub(super) fn release(&mut self, id: u64) {
        self.pending.retain(|&i| i != id);
        if self.active == Some(id) {
            self.active = None;
            self.advance();
        }
    }

    pub(super) fn park(&mut self, id: u64, wake: std::sync::mpsc::Sender<()>) {
        let Some(op) = self.ops.iter_mut().find(|o| o.id == id) else { return };
        if op.cancel.load(Ordering::Relaxed) {
            return;
        }
        op.parked = Some(wake);
        // Resume may have been clicked before the last worker stopped.
        if !op.held {
            self.pending.push(id);
        }
        self.active = None;
        self.advance();
    }

    pub(super) fn toggle_local(&mut self, id: u64) {
        let Some(op) = self.ops.iter_mut().find(|o| o.id == id) else { return };
        if op.phase != OpPhase::Running || op.cancel.load(Ordering::Relaxed) {
            return;
        }
        op.held = !op.held;
        if op.held {
            self.pending.retain(|&i| i != id);
            if self.active == Some(id) {
                op.paused.store(true, Ordering::Relaxed);
                op.stats.pause();
            }
        } else if self.active != Some(id) {
            self.pending.push(id);
            self.advance();
        }
    }

    pub(super) fn reorder(&mut self, id: u64, delta: isize) {
        let Some(i) = self.pending.iter().position(|&v| v == id) else { return };
        if let Some(j) = i.checked_add_signed(delta).filter(|&j| j < self.pending.len()) {
            self.pending.swap(i, j);
        }
    }

    pub(crate) fn render_transfer_panel(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        use crate::settings::ThemePref;
        let p = match crate::settings::theme_override() {
            ThemePref::Light => Palette::light(),
            ThemePref::Dark => Palette::dark(),
            ThemePref::Black => Palette::black(),
            ThemePref::System => match cx.window_appearance() {
                WindowAppearance::Dark | WindowAppearance::VibrantDark => Palette::dark(),
                _ => Palette::light(),
            },
        };
        let entity = cx.entity();
        let mut list = v_flex().gap_1().text_color(p.text);
        let live = self.ops.iter().filter(|o| o.local && o.phase == OpPhase::Running);
        let active = live.clone().filter(|o| self.active == Some(o.id));
        let waiting = self.pending.iter().filter_map(|id| live.clone().find(|o| o.id == *id));
        let held = live.clone().filter(|o| self.active != Some(o.id) && !o.queued());
        let history = self.ops.iter().rev().filter(|o| o.local && o.phase != OpPhase::Running);
        for op in active.chain(waiting).chain(held).chain(history) {
            let id = op.id;
            let mut row = v_flex().flex_shrink_0().child(render_op(&entity, op, &p, self.is_expanded(id)));
            if let Some(i) = self.pending.iter().position(|&v| v == id) {
                let mut buttons = h_flex().px_3().gap_1();
                for (delta, key, icon, label) in [(-1, "queue-up", L::ChevronUp, t!("Yukarı taşı")), (1, "queue-down", L::ChevronDown, t!("Aşağı taşı"))] {
                    if (delta < 0 && i == 0) || (delta > 0 && i + 1 == self.pending.len()) {
                        continue;
                    }
                    let ops = entity.clone();
                    buttons = buttons.child(div().id((key, id as usize)).p_1().cursor_pointer()
                        .hover(|s| s.bg(p.hover)).child(Icon::new(icon).size(px(16.)))
                        .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(label).build(w, cx))
                        .on_click(move |_, _, cx| ops.update(cx, |o, cx| {
                            o.reorder(id, delta);
                            cx.notify();
                        })));
                }
                row = row.child(buttons);
            }
            list = list.child(row);
        }
        div().id("transfer-panel-list").size_full().overflow_y_scroll().child(list)
    }
}
