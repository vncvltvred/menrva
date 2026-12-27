//! Render the exact native receipt widget using controlled receipt values.
//! These are software examples, not invented native material commits.
use super::*;
use egui::{Context, Pos2, RawInput, Rect, Shape, vec2};

fn printed(r: WetReceipt) -> Vec<String> {
    let ctx = Context::default();
    crate::look::install_fonts_now(&ctx);
    let mut out = ctx.run_ui(
        RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 900.))), ..Default::default() },
        |ui| show_material_receipt(ui, r),
    );
    out.textures_delta.clear();
    fn collect(shape: &Shape, lines: &mut Vec<String>) {
        match shape {
            Shape::Text(t) => lines.push(t.galley.text().to_owned()),
            Shape::Vec(shapes) => {
                for s in shapes {
                    collect(s, lines);
                }
            }
            _ => {}
        }
    }
    let mut lines = Vec::new();
    for clipped in &out.shapes {
        collect(&clipped.shape, &mut lines);
    }
    lines
}

#[test]
fn native_material_receipt_names_gross_and_signed_net_independently_of_spatial_or_fixed_change() {
    let cases = [
        (
            WetReceipt { introduced: 200, returned: 50, deposited: 200, picked: 50, moved: 18, ..Default::default() },
            "+150",
        ),
        (WetReceipt { returned: 80, deposited: 20, picked: 100, moved: 48, ..Default::default() }, "-80"),
        (WetReceipt { deposited: 128, picked: 128, moved: 23, ..Default::default() }, "0"),
        (WetReceipt { fixed: 17, ..Default::default() }, "0"),
    ];
    for (r, net) in cases {
        let lines = printed(r);
        assert!(lines.contains(&format!(
            "{}: {} | {}: {}",
            tr("Introduced"),
            r.introduced,
            tr("Returned"),
            r.returned
        )));
        assert!(lines.contains(&format!(
            "{}: {} | {}: {}",
            tr("Gross deposited"),
            r.deposited,
            tr("Gross picked up"),
            r.picked
        )));
        assert!(lines.contains(&format!("{}: {}", tr("Net canvas stock exchange"), net)));
        assert!(lines.contains(&format!("{}: {} | {}: {}", tr("Moved within canvas"), r.moved, tr("Fixed"), r.fixed)));
        assert!(lines.iter().any(|s| s.contains(tr("Net is deposited minus picked up, in virtual stock units. Gross counts can include the same material more than once. Zero net does not mean unchanged pixels, position, or curing state."))));
        assert_eq!(net_canvas_exchange(r), net.parse::<i128>().unwrap());
        // These controlled stock flows balance; moved/fixed are not another
        // debit or credit against the canvas exchange.
        assert_eq!(net_canvas_exchange(r), i128::from(r.introduced) - i128::from(r.returned));
    }
}

#[test]
fn receipt_net_is_exact_at_full_counter_extremes_without_wrap_or_saturation() {
    for (deposited, picked, net) in [
        (u64::MAX, 0, i128::from(u64::MAX)),
        (0, u64::MAX, -i128::from(u64::MAX)),
        (u64::MAX, u64::MAX, 0),
        (u64::MAX, u64::MAX - 1, 1),
    ] {
        assert_eq!(net_canvas_exchange(WetReceipt { deposited, picked, ..Default::default() }), net);
    }
}
