//! Experimental native GPUI window. The shipping canvas is intentionally not attached.

mod layout;

use gpui::{App, Bounds, Context, QuitMode, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size};
use layout::{Inspector, Layout, ShellLayout};

const CHROME: u32 = 0x19181a;
const PANEL: u32 = 0x222124;
const WELL: u32 = 0x111113;
const EDGE: u32 = 0x343136;
const INK: u32 = 0xece7e2;
const MUTED: u32 = 0xbbb2b5;
const CRIMSON: u32 = 0x73313a;
const TEAL: u32 = 0x50b8aa;
const PAPER: u32 = 0xe8dfd0;
const PAPER_INK: u32 = 0x564b43;

#[derive(Default)]
struct Studio {
    layout: ShellLayout,
}

impl Studio {
    fn layout_button(&self, layout: Layout, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, label) = match layout {
            Layout::Studio => ("studio-layout", "Studio"),
            Layout::Canvas => ("canvas-layout", "Canvas only"),
        };
        div()
            .id(id)
            .px_3()
            .py_2()
            .rounded_md()
            .text_sm()
            .bg(rgb(if self.layout.layout == layout { CRIMSON } else { PANEL }))
            .text_color(rgb(INK))
            .cursor_pointer()
            .on_click(cx.listener(move |studio, _, _, cx| {
                studio.layout.set_layout(layout);
                cx.notify();
            }))
            .child(label)
    }

    fn inspector_tab(&self, inspector: Inspector, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(inspector.label())
            .px_2()
            .py_2()
            .rounded_md()
            .text_sm()
            .bg(rgb(if self.layout.inspector == inspector { CRIMSON } else { PANEL }))
            .text_color(rgb(INK))
            .cursor_pointer()
            .on_click(cx.listener(move |studio, _, _, cx| {
                studio.layout.set_inspector(inspector);
                cx.notify();
            }))
            .child(inspector.label())
    }

    fn tool_rail(&self) -> impl IntoElement {
        let mut rail = div()
            .w(px(96.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgb(PANEL))
            .border_r_1()
            .border_color(rgb(EDGE))
            .child(div().text_sm().text_color(rgb(MUTED)).child("TOOLS"));
        // Static labels until the engine adapter owns real tool actions.
        for name in ["Brush", "Eraser", "Blend", "Select", "Move"] {
            rail = rail.child(div().px_2().py_2().text_sm().text_color(rgb(MUTED)).child(name));
        }
        rail.child(div().text_xs().text_color(rgb(MUTED)).child("Not connected"))
    }

    fn inspector_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut tabs = div().flex().gap_1();
        for inspector in Inspector::ALL {
            tabs = tabs.child(self.inspector_tab(inspector, cx));
        }
        div()
            .w(px(264.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .bg(rgb(PANEL))
            .border_l_1()
            .border_color(rgb(EDGE))
            .child(div().text_sm().text_color(rgb(MUTED)).child("INSPECTOR"))
            .child(tabs)
            .child(div().text_xl().text_color(rgb(INK)).child(self.layout.inspector.label()))
            .child(div().text_sm().text_color(rgb(MUTED)).child(self.layout.inspector.description()))
            .child(div().text_xs().text_color(rgb(MUTED)).child("Layout preview only"))
    }

    fn canvas_placeholder(&self) -> impl IntoElement {
        div().flex_1().min_w_0().min_h_0().p_6().flex().justify_center().items_center().bg(rgb(WELL)).child(
            div()
                .size_full()
                .bg(rgb(PAPER))
                .border_1()
                .border_color(rgb(EDGE))
                .shadow_lg()
                .flex()
                .flex_col()
                .gap_2()
                .items_center()
                .justify_center()
                .text_color(rgb(PAPER_INK))
                .child(div().text_xl().child("Canvas not attached"))
                .child(div().text_sm().child("No document is loaded. This is the GPUI shell.")),
        )
    }
}

impl Render for Studio {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = div()
            .w_full()
            .h(px(52.0))
            .flex_shrink_0()
            .px_4()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(rgb(EDGE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().text_xl().text_color(rgb(INK)).child("Menrva"))
                    .child(div().text_xs().text_color(rgb(TEAL)).child("GPUI EXPERIMENT")),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(self.layout_button(Layout::Studio, cx))
                    .child(self.layout_button(Layout::Canvas, cx)),
            );
        let mut body = div().flex_1().min_h_0().min_w_0().flex();
        if self.layout.panels_visible() {
            body = body.child(self.tool_rail());
        }
        body = body.child(self.canvas_placeholder());
        if self.layout.panels_visible() {
            body = body.child(self.inspector_panel(cx));
        }
        div().size_full().flex().flex_col().bg(rgb(CHROME)).text_color(rgb(INK)).child(title).child(body).child(
            div()
                .h(px(28.0))
                .flex_shrink_0()
                .px_4()
                .flex()
                .items_center()
                .justify_between()
                .border_t_1()
                .border_color(rgb(EDGE))
                .text_xs()
                .text_color(rgb(MUTED))
                .child("No artwork · no renderer or pen input")
                .child("Independent preview"),
        )
    }
}

fn main() {
    gpui_platform::application().with_quit_mode(QuitMode::LastWindowClosed).run(|app: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.0), px(840.0)), app);
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        app.open_window(options, |_, cx| cx.new(|_| Studio::default())).detach_and_log_err(app);
        app.activate(true);
    });
}
