//! The network map: zones as bands, machines as nodes.
//!
//! The state of a node is always given by its shape as well as its colour.

use eframe::egui::{
    Align2, CornerRadius, Pos2, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
    pos2, vec2,
};
use engine::{Access, NodeView, Zone};

use crate::play::{Focus, Play};
use crate::theme::Theme;
use crate::widgets::halo_text;

const RADIUS: f32 = 16.0;
/// Above this number of machines in a zone, names need two separate rows and
/// addresses are only in the notebook and in the card of a node.
const ROOMY: usize = 4;

fn is_crowded(nodes: &[NodeView], zone: Zone) -> bool {
    nodes.iter().filter(|node| node.zone == zone).count() > ROOMY
}

fn zone_name(zone: Zone) -> &'static str {
    match zone {
        Zone::Outside => "Outside",
        Zone::Dmz => "DMZ",
        Zone::Internal => "Internal",
        Zone::Core => "Core",
    }
}

fn state_name(access: Access) -> &'static str {
    match access {
        Access::Unknown => "not found yet",
        Access::Discovered => "found, not scanned",
        Access::Scanned => "scanned",
        Access::User => "user access",
        Access::Root => "root",
    }
}

/// Draws the map. Returns the address to insert when a node is chosen.
pub fn show(ui: &mut Ui, theme: &Theme, play: &mut Play, area: Rect) -> Option<String> {
    let nodes = play.game.nodes();
    draw_contours(ui, theme, area);
    let positions = draw_zones(ui, theme, &nodes, area);
    draw_links(ui, theme, play, &nodes, &positions);

    let mut chosen = None;
    let mut detailed = None;
    for (index, node) in nodes.iter().enumerate() {
        let hit = Rect::from_center_size(positions[index], Vec2::splat(56.0));
        let response = ui.interact(hit, ui.scope_id().with(("node", index)), Sense::click());
        let title = node.name.clone().unwrap_or("Unknown machine".to_string());
        response.widget_info(|| {
            let text = format!("{title}, {}", state_name(node.access));
            WidgetInfo::labeled(Role::Button, true, text)
        });
        let selected = play.focus == Focus::Map && play.selected == index;
        if response.hovered() || (selected && detailed.is_none()) {
            detailed = Some(index);
        }
        if response.clicked() {
            chosen = node.ip.clone();
        }
        draw_node(
            ui,
            theme,
            node,
            positions[index],
            index,
            play.run,
            selected || response.hovered(),
            is_crowded(&nodes, node.zone),
        );
    }
    if let Some(index) = detailed {
        draw_details(ui, theme, &nodes[index], area);
    }
    chosen
}

/// Height lines, as on a survey map. Pure decoration, always the same.
fn draw_contours(ui: &Ui, theme: &Theme, area: Rect) {
    let painter = ui.painter_at(area);
    let stroke = Stroke::new(1.0, theme.colors.line.gamma_multiply(0.35));
    for (x, y, angle) in [(0.25, 0.38, -0.3_f32), (0.8, 0.68, 0.1), (0.4, 0.95, 0.4)] {
        let center = area.min + vec2(area.width() * x, area.height() * y);
        for ring in 1..7 {
            let radius = vec2(27.0, 19.0) * ring as f32;
            let points: Vec<Pos2> = (0..48)
                .map(|i| {
                    let turn = i as f32 / 48.0 * std::f32::consts::TAU;
                    // A slight wobble keeps the rings from looking mechanical.
                    let wobble = 1.0 + 0.05 * (turn * 3.0 + x * 9.0).sin();
                    let (sin, cos) = (turn + angle).sin_cos();
                    center + vec2(radius.x * cos, radius.y * sin) * wobble
                })
                .collect();
            painter.add(Shape::closed_line(points, stroke));
        }
    }
}

/// Draws one band per zone in use, and places the nodes in it.
fn draw_zones(ui: &Ui, theme: &Theme, nodes: &[NodeView], area: Rect) -> Vec<Pos2> {
    let colors = theme.colors;
    let zones: Vec<Zone> = [Zone::Outside, Zone::Dmz, Zone::Internal, Zone::Core]
        .into_iter()
        .filter(|zone| nodes.iter().any(|node| node.zone == *zone))
        .collect();
    let mut positions = vec![area.center(); nodes.len()];
    let first = (area.height() * 0.22).max(110.0);
    let others = (area.height() - first) / (zones.len().max(2) - 1) as f32;
    let mut top = area.top();
    for zone in &zones {
        let height = if *zone == Zone::Outside {
            first
        } else {
            others
        };
        if top > area.top() {
            ui.painter()
                .hline(area.x_range(), top, Stroke::new(1.5, colors.line));
        }
        ui.painter().text(
            pos2(area.left() + 12.0, top + 8.0),
            Align2::LEFT_TOP,
            zone_name(*zone),
            theme.label(14.0),
            colors.mute,
        );
        let members: Vec<usize> = (0..nodes.len())
            .filter(|i| nodes[*i].zone == *zone)
            .collect();
        let (share, gap) = if is_crowded(nodes, *zone) {
            (0.27, 64.0)
        } else {
            (0.42, 34.0)
        };
        for (rank, index) in members.iter().enumerate() {
            let step = (rank + 1) as f32 / (members.len() + 1) as f32;
            // One node in two sits lower, to leave room for the names.
            let drop = if rank % 2 == 1 { gap } else { 0.0 };
            let y = top + (height * share).min(110.0) + drop;
            positions[*index] = pos2(area.left() + area.width() * step, y);
        }
        top += height;
    }
    positions
}

fn draw_links(ui: &Ui, theme: &Theme, play: &Play, nodes: &[NodeView], positions: &[Pos2]) {
    let colors = theme.colors;
    for link in play.game.links() {
        let (from, to) = (positions[link.from], positions[link.to]);
        let direction = (to - from).normalized();
        let start = from + direction * (RADIUS + 2.0);
        let end = to - direction * (RADIUS + 8.0);
        if nodes[link.to].access == Access::Unknown {
            let stroke = Stroke::new(1.5, colors.mute);
            ui.painter()
                .extend(Shape::dashed_line(&[start, end], stroke, 4.0, 6.0));
            continue;
        }
        ui.painter()
            .line_segment([start, end], Stroke::new(1.5, colors.ink));
        // When a pivot opens, the thick line grows from one machine to the next.
        let id = ui.scope_id().with(("link", play.run, link.from, link.to));
        let progress = ui
            .ctx()
            .animate_bool_with_time(id, link.open, theme.seconds(1.1));
        if progress > 0.0 {
            let tip = start + (end - start) * progress;
            ui.painter()
                .line_segment([start, tip], Stroke::new(4.5, colors.accent));
            if progress < 1.0 {
                ui.painter().circle_filled(tip, 7.0, colors.marker);
            }
        }
    }
}

#[expect(clippy::too_many_arguments)]
fn draw_node(
    ui: &Ui,
    theme: &Theme,
    node: &NodeView,
    at: Pos2,
    index: usize,
    run: u32,
    highlighted: bool,
    crowded: bool,
) {
    let colors = theme.colors;
    let painter = ui.painter();
    let ink = Stroke::new(2.0, colors.ink);

    // A ring closes in on the node when its state improves.
    let level = node.access as usize as f32;
    let id = ui.scope_id().with(("level", run, index));
    let shown = ui
        .ctx()
        .animate_value_with_time(id, level, theme.seconds(0.7));
    let gap = (level - shown).clamp(0.0, 1.0);
    if gap > 0.0 {
        let stroke = Stroke::new(2.0, colors.accent.gamma_multiply(1.0 - gap * 0.7));
        painter.circle_stroke(at, 24.0 + gap * 34.0, stroke);
    }
    if highlighted {
        painter.circle_filled(at, 28.0, colors.marker);
    }
    if node.is_relay {
        painter.circle_filled(at, RADIUS, colors.ink);
    } else {
        match node.access {
            Access::Unknown => {
                painter.circle_filled(at, RADIUS - 2.0, colors.sheet);
                let points: Vec<Pos2> = (0..=32)
                    .map(|i| {
                        let turn = i as f32 / 32.0 * std::f32::consts::TAU;
                        at + Vec2::angled(turn) * (RADIUS - 2.0)
                    })
                    .collect();
                let stroke = Stroke::new(1.5, colors.mute);
                painter.extend(Shape::dashed_line(&points, stroke, 3.0, 4.0));
            }
            Access::Discovered => {
                painter.circle(at, RADIUS, colors.sheet, ink);
            }
            Access::Scanned => {
                painter.circle(at, RADIUS, colors.sheet, ink);
                painter.line_segment([at - vec2(7.0, 0.0), at + vec2(7.0, 0.0)], ink);
                painter.line_segment([at - vec2(0.0, 7.0), at + vec2(0.0, 7.0)], ink);
            }
            Access::User => {
                painter.circle(at, RADIUS, colors.sheet, ink);
                let half: Vec<Pos2> = (0..=24)
                    .map(|i| {
                        let turn = i as f32 / 24.0 * std::f32::consts::PI;
                        at + Vec2::angled(turn) * (RADIUS - 1.0)
                    })
                    .collect();
                painter.add(Shape::convex_polygon(half, colors.accent, ink));
            }
            Access::Root => {
                painter.circle(at, RADIUS, colors.accent, ink);
                painter.circle_filled(at, 5.0, colors.sheet);
            }
        }
    }
    if node.is_here {
        // A flag planted where the shell is.
        let foot = at + vec2(RADIUS - 2.0, -RADIUS + 2.0);
        let top = foot - vec2(0.0, 24.0);
        painter.line_segment([foot, top], ink);
        painter.add(Shape::convex_polygon(
            vec![top, top + vec2(17.0, 5.5), top + vec2(0.0, 11.0)],
            colors.detection_bar.lerp_to_gamma(colors.error, 0.5),
            Stroke::NONE,
        ));
    }
    let inks = (colors.ink, colors.sheet);
    if node.is_relay {
        let side = at + vec2(30.0, 0.0);
        halo_text(
            ui,
            side,
            Align2::LEFT_CENTER,
            "relay (you)",
            theme.strong(15.0),
            inks,
        );
        return;
    }
    let below = at + vec2(0.0, 28.0);
    let name = node.name.as_deref().unwrap_or("Unknown");
    let rect = halo_text(
        ui,
        below,
        Align2::CENTER_TOP,
        name,
        theme.strong(15.0),
        inks,
    );
    if let Some(ip) = node.ip.as_ref().filter(|_| !crowded) {
        let inks = (colors.mute, colors.sheet);
        let below = pos2(at.x, rect.bottom());
        halo_text(ui, below, Align2::CENTER_TOP, ip, theme.label(14.0), inks);
    }
}

/// A card for the hovered or selected node, away from it: at the top of the map
/// for the last zone, at the bottom for the others.
fn draw_details(ui: &Ui, theme: &Theme, node: &NodeView, area: Rect) {
    let colors = theme.colors;
    let mut text = match (&node.name, &node.ip) {
        (Some(name), Some(ip)) => format!("{name}\n{ip}\n"),
        _ => "Unknown machine\n".to_string(),
    };
    text += if node.is_relay {
        "your own machine"
    } else {
        state_name(node.access)
    };
    for port in &node.ports {
        text += &format!("\n{port}");
    }
    if node.ip.is_some() {
        text += "\nClick to insert the address";
    }
    let width = area.width() - 48.0;
    let galley = ui
        .painter()
        .layout(text, theme.label(14.5), colors.ink, width);
    let height = galley.size().y + 20.0;
    let top = match node.zone {
        Zone::Core => area.top() + 12.0,
        Zone::Outside | Zone::Dmz | Zone::Internal => area.bottom() - 12.0 - height,
    };
    let card = Rect::from_min_size(
        pos2(area.left() + 12.0, top),
        vec2(area.width() - 24.0, height),
    );
    ui.painter().rect(
        card,
        CornerRadius::ZERO,
        colors.sheet,
        Stroke::new(1.5, colors.ink),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(card.min + vec2(12.0, 10.0), galley, colors.ink);
}
