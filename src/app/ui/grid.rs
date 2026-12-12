// src/app/ui/grid.rs
use crate::app::scheduled::RecordingStatus;
use crate::app::types::AiringQuality;
use eframe::egui as eg;

pub const H_SPACING: f32 = 4.0;
pub const V_SPACING: f32 = 10.0;

fn draw_corner_badge(p: &eframe::egui::Painter, rect: eg::Rect, label: &str) {
    if label.is_empty() {
        return;
    }
    let pad = 6.0;
    let size = eg::vec2(48.0, 20.0);
    let r = eg::Rect::from_min_max(
        eg::pos2(rect.right() - pad - size.x, rect.top() + pad),
        eg::pos2(rect.right() - pad, rect.top() + pad + size.y),
    );

    let visuals = p.ctx().style().visuals.clone();
    let bg = visuals.extreme_bg_color.gamma_multiply(0.92);
    let fg = visuals.strong_text_color();

    p.rect_filled(r, eg::Rounding::same(6.0), bg);
    p.rect_stroke(r, eg::Rounding::same(6.0), eg::Stroke::new(1.0, fg));
    p.text(
        r.center(),
        eg::Align2::CENTER_CENTER,
        label,
        eg::FontId::monospace(12.0),
        fg,
    );
}

// Both the guide card and the larger preview use the same recording badge.
// Return whether the badge needs the extra width for a film or alternate showing.
pub(crate) fn draw_recording_badge(
    ui: &mut eg::Ui,
    id: eg::Id,
    poster: eg::Rect,
    recording: RecordingStatus,
    other: RecordingStatus,
    on_air: bool,
) -> bool {
    use RecordingStatus::*;
    let (label, tooltip) = match recording.max(other) {
        None => return false,
        Exact if recording == Exact => ("REC", "Scheduled to record this showing"),
        Exact => (
            "Other REC",
            "A different showing of this film is scheduled to record",
        ),
        Slot if recording == Slot => ("REC?", "Recording scheduled, channel unconfirmed"),
        Slot => (
            "Other REC",
            "Another showing is booked, but its channel is unconfirmed",
        ),
        Film if recording == Film && on_air => {
            ("Film REC", "On air now · Recording requested for this film")
        }
        Film => ("Film REC", "Recording requested for this film"),
    };
    let wide = label.len() > 4;
    let rect = eg::Rect::from_min_size(
        poster.left_top() + eg::vec2(6.0, 6.0),
        eg::vec2(if wide { 76.0 } else { 44.0 }, 22.0),
    );
    let p = ui.painter();
    p.rect_filled(rect, 6.0, eg::Color32::from_rgb(200, 40, 40));
    p.rect_stroke(
        rect,
        6.0,
        eg::Stroke::new(1.0, eg::Color32::from_rgb(140, 16, 16)),
    );
    p.text(
        rect.center(),
        eg::Align2::CENTER_CENTER,
        label,
        eg::FontId::monospace(13.0),
        eg::Color32::WHITE,
    );
    ui.interact(rect, id.with("rec"), eg::Sense::hover())
        .on_hover_text(tooltip);
    wide
}

impl crate::app::PexApp {
    pub(crate) fn ui_render_grouped_grid(
        &mut self,
        ui: &mut eg::Ui,
        ctx: &eg::Context,
        mut uploads_left: usize,
    ) {
        self.handle_keyboard_navigation(ctx);

        let now = std::time::SystemTime::now();
        let guide = self.filtered_guide_at(now);
        let groups = guide.days;
        self.sync_selection_with_groups(&groups);
        self.grid_rows.clear();

        let card_w: f32 = self.poster_width_ui;
        let text_h: f32 = 56.0;
        let card_h: f32 = card_w.mul_add(1.5, text_h);
        let scale = (card_w, ctx.pixels_per_point());
        if self.grid_card_scale != scale {
            self.grid_card_sizes.clear();
            self.grid_card_scale = scale;
        }
        self.grid_card_sizes.resize(self.rows.len(), eg::Vec2::ZERO);
        let screen_reader = ctx.options(|options| options.screen_reader);

        eg::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                for (bucket, idxs) in groups {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.heading(crate::app::utils::format_day_label(bucket));
                    ui.add_space(4.0);

                    // An oversized widget can expand the layout beyond the view.
                    // Keep all columns in the visible area beside Details.
                    let avail = ui
                        .available_rect_before_wrap()
                        .intersect(ui.clip_rect())
                        .width();
                    let cols = ((avail + H_SPACING) / (card_w + H_SPACING))
                        .floor()
                        .max(1.0) as usize;

                    let used =
                        (cols as f32).mul_add(card_w, (cols.saturating_sub(1)) as f32 * H_SPACING);
                    let left_pad = ((avail - used) * 0.5).max(0.0);
                    for row_indices in idxs.chunks(cols) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing = eg::vec2(H_SPACING, V_SPACING);
                            ui.add_space(left_pad);

                            for &idx in row_indices {
                                // Wrapped captions can grow beyond card_h. Reserve the exact
                                // measured bounds so scrolling and keyboard targets stay stable.
                                let measured = self.grid_card_sizes[idx];
                                let bounds =
                                    eg::Rect::from_min_size(ui.next_widget_position(), measured);
                                if measured != eg::Vec2::ZERO
                                    && !screen_reader
                                    && self.scroll_to_idx != Some(idx)
                                    && !ui.is_rect_visible(bounds.expand(2.0))
                                {
                                    ui.allocate_space(measured);
                                    continue;
                                }
                                let card = ui.allocate_ui_with_layout(
                                    eg::vec2(card_w, card_h),
                                    eg::Layout::top_down(eg::Align::Min),
                                    |ui| {
                                        ui.set_min_size(eg::vec2(card_w, card_h));
                                        let rect = ui.max_rect();

                                        // selection
                                        let id = eg::Id::new(("card_sel", idx));
                                        if ui.interact(rect, id, eg::Sense::click()).clicked() {
                                            self.selected_idx = Some(idx);
                                        }

                                        // opportunistic upload
                                        if uploads_left > 0
                                            && ui.is_rect_visible(rect)
                                            && self.try_lazy_upload_row(ctx, idx)
                                        {
                                            uploads_left -= 1;
                                        }

                                        // rects
                                        let poster_rect = eg::Rect::from_min_max(
                                            rect.min,
                                            eg::pos2(
                                                rect.min.x + card_w,
                                                card_w.mul_add(1.5, rect.min.y),
                                            ),
                                        );
                                        let text_rect = eg::Rect::from_min_max(
                                            eg::pos2(rect.min.x, poster_rect.max.y),
                                            rect.max,
                                        );

                                        if self.scroll_to_idx == Some(idx) {
                                            ui.scroll_to_rect(rect, Some(eg::Align::Center));
                                            self.scroll_to_idx = None;
                                        }

                                        if let Some(row) = self.rows.get(idx) {
                                            // Poster
                                            if let Some(tex) = self.poster_textures.get(&row.key) {
                                                ui.painter().image(
                                                    tex.id(),
                                                    poster_rect,
                                                    eg::Rect::from_min_max(
                                                        eg::pos2(0.0, 0.0),
                                                        eg::pos2(1.0, 1.0),
                                                    ),
                                                    eg::Color32::WHITE,
                                                );
                                            } else {
                                                ui.painter().rect_filled(
                                                    poster_rect,
                                                    6.0,
                                                    eg::Color32::from_gray(40),
                                                );
                                            }

                                            let better_hd_available = row.hd_upgrade();
                                            if row.owned && self.dim_owned && !better_hd_available {
                                                let alpha = (self.dim_strength_ui.clamp(0.10, 0.90)
                                                    * 255.0)
                                                    as u8;
                                                ui.painter().rect_filled(
                                                    poster_rect.expand(0.5),
                                                    eg::Rounding::ZERO,
                                                    eg::Color32::from_black_alpha(alpha),
                                                );
                                            }

                                            let other = guide
                                                .scheduled_elsewhere
                                                .get(&idx)
                                                .copied()
                                                .unwrap_or_default();
                                            let wide_badge = draw_recording_badge(
                                                ui,
                                                id,
                                                poster_rect,
                                                row.recording_at(now),
                                                other,
                                                row.on_air_at(now),
                                            );
                                            if row.airing_quality == AiringQuality::Hd {
                                                let label = if better_hd_available {
                                                    "HD ↑"
                                                } else {
                                                    "HD"
                                                };
                                                let offset = if wide_badge && card_w < 140.0 {
                                                    26.0
                                                } else {
                                                    0.0
                                                };
                                                draw_corner_badge(
                                                    ui.painter(),
                                                    poster_rect.translate(eg::vec2(0.0, offset)),
                                                    label,
                                                );
                                            }

                                            // Label
                                            let title_line = row.year.map_or_else(
                                                || row.title.clone(),
                                                |y| format!("{} ({})", row.title, y),
                                            );
                                            let ch = row.channel.as_deref().unwrap_or("—");
                                            let line2 = match row.airing_quality {
                                                AiringQuality::Hd => format!("{ch} • HD"),
                                                AiringQuality::Sd => format!("{ch} • SD"),
                                                AiringQuality::Unknown => ch.to_owned(),
                                            };
                                            let tm = row
                                                .airing
                                                .map(crate::app::utils::hhmm_utc)
                                                .unwrap_or_else(|| "—".into());
                                            let line3 = tm + " UTC";

                                            let label_text = format!(
                                                "{title}\n{line2}\n{line3}",
                                                title = title_line
                                            );

                                            ui.allocate_ui_at_rect(text_rect, |ui| {
                                                ui.add(
                                                    eg::Label::new(
                                                        eg::RichText::new(label_text).size(14.0),
                                                    )
                                                    .wrap(),
                                                );
                                            });

                                            // Selection stroke
                                            if self.selected_idx == Some(idx) {
                                                let highlight = poster_rect.expand(2.0);
                                                ui.painter().rect_stroke(
                                                    highlight,
                                                    6.0,
                                                    eg::Stroke::new(2.0, eg::Color32::YELLOW),
                                                );
                                            }
                                        }
                                    },
                                );
                                self.grid_card_sizes[idx] = card.response.rect.size();
                            }
                        });
                        self.grid_rows.push(row_indices.to_vec());
                    }
                }
            });
        if uploads_left == 0 {
            ctx.request_repaint();
        }
    }
}
