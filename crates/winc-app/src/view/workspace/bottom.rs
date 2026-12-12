use crate::app::terminal::HeaderHit;
use crate::app::workspace::bottom::{HEADER, Hit, Page};
use crate::view::*;

pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let card = app.terminal.panels.card;
    if card.w <= 0.0 || card.h <= 0.0 {
        return;
    }
    let p = &*app.palette;
    frame.surface(card, p.editor_bg);
    let header = Rect::new(card.x, card.y, card.w, HEADER.min(card.h));
    let hide = Rect::new(header.right() - 30.0, header.y + 4.0, 24.0, 24.0);
    let maximize = Rect::new(hide.x - 28.0, hide.y, 24.0, 24.0);
    let mut hits = Vec::new();
    for (rect, hit) in [(hide, Hit::Hide), (maximize, Hit::Maximize)] {
        let hovered = app.pointer.hover == Hover::TerminalHeader(HeaderHit::Bottom(hit));
        draw_button(frame, p, rect, header, hovered, false);
        if hit == Hit::Hide {
            icons::collapse(
                frame,
                center(rect),
                icons::Direction::Down,
                p.text_muted,
                header,
            );
        } else if app.terminal.primary.maximized {
            icons::shrink(frame, center(rect), p.text_muted, header);
        } else {
            icons::expand(frame, center(rect), p.text_muted, header);
        }
        hits.push((rect, hit));
    }
    let mut pages = app.bottom_pages();
    let mut available = (maximize.x - header.x - 12.0).max(0.0);
    let needed: f32 = pages
        .iter()
        .map(|page| {
            frame.measure(Font::ui(app.fonts.ui_small), page.label())
                + if matches!(page, Page::Aux(_) | Page::Extract) {
                    36.0
                } else {
                    22.0
                }
        })
        .sum();
    if needed > available {
        let more = Rect::new(maximize.x - 28.0, hide.y, 24.0, 24.0);
        let hovered = app.pointer.hover == Hover::TerminalHeader(HeaderHit::Bottom(Hit::Pages));
        draw_button(frame, p, more, header, hovered, false);
        ui_text_small(frame, app, more.x + 7.0, more, "▾", p.text, more);
        hits.push((more, Hit::Pages));
        pages.retain(|page| *page == app.bottom_selected());
        available = (available - 28.0).max(0.0);
    }
    let max_width = (available - 2.0 * pages.len().saturating_sub(1) as f32).max(0.0)
        / pages.len().max(1) as f32;
    let mut x = header.x + 6.0;
    for page in pages {
        let label = page.label();
        let closable = matches!(page, Page::Aux(_) | Page::Extract);
        let chrome = if closable { 34.0 } else { 20.0 };
        let width = (frame.measure(Font::ui(app.fonts.ui_small), label) + chrome).min(max_width);
        let rect = Rect::new(x, header.y + 3.0, width, header.h - 6.0);
        let selected = app.bottom_selected() == page;
        let hovered =
            app.pointer.hover == Hover::TerminalHeader(HeaderHit::Bottom(Hit::Page(page)));
        if selected || hovered {
            frame.rounded(
                rect,
                RADIUS_ROW,
                if selected {
                    p.selected_inactive
                } else {
                    p.hover
                },
            );
        }
        let text = ellipsize(frame, label, app.fonts.ui_small, (width - chrome).max(0.0));
        ui_text_small(
            frame,
            app,
            x + 8.0,
            rect,
            &text,
            if selected { p.text } else { p.text_muted },
            rect,
        );
        if closable {
            let close = Rect::new(rect.right() - 20.0, rect.y, 18.0, rect.h);
            icons::close(frame, center(close), 6.0, p.text_dim, rect);
            hits.push((close, Hit::Close(page)));
        }
        hits.push((rect, Hit::Page(page)));
        x += width + 2.0;
    }
    frame.rect(
        Rect::new(card.x, header.bottom() - 1.0, card.w, 1.0),
        p.separator,
    );
    if app.terminal.primary.open {
        app.terminal.panels.hits = hits;
    }
}
