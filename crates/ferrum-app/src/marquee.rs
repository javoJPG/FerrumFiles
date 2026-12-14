use crate::message::Message;
use crate::state::PaneId;
use ferrum_core::VfsUri;
use iced::advanced::layout;
use iced::advanced::mouse;
use iced::advanced::overlay;
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget};
use iced::{
    Background, Border, Color, Element, Event, Length, Point, Rectangle, Shadow, Size, Theme,
    Vector, window,
};

const DRAG_THRESHOLD: f32 = 6.0;

#[derive(Debug, Clone)]
struct ItemMeta {
    visible_idx: usize,
    uri: VfsUri,
}

/// Zero-overhead pass-through wrapper that tags each file entry card/row with its
/// `(visible_idx, VfsUri)` so `SelectablePane` can perform exact hit-testing and
/// rubber-band (marquee) intersection against iced's real layout rectangles.
pub struct SelectableItem<'a, Renderer = iced::Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    visible_idx: usize,
    uri: VfsUri,
}

impl<'a, Renderer> SelectableItem<'a, Renderer> {
    pub fn new(
        visible_idx: usize,
        uri: VfsUri,
        content: impl Into<Element<'a, Message, Theme, Renderer>>,
    ) -> Self {
        Self {
            content: content.into(),
            visible_idx,
            uri,
        }
    }
}

pub fn selectable_item<'a>(
    visible_idx: usize,
    uri: VfsUri,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(SelectableItem::new(visible_idx, uri, content))
}

impl<Renderer> Widget<Message, Theme, Renderer> for SelectableItem<'_, Renderer>
where
    Renderer: renderer::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ItemMeta>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(ItemMeta {
            visible_idx: self.visible_idx,
            uri: self.uri.clone(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let meta = tree.state.downcast_mut::<ItemMeta>();
        meta.visible_idx = self.visible_idx;
        meta.uri = self.uri.clone();
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        renderer_style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            renderer_style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[derive(Default)]
struct DragState {
    pressing: bool,
    dragging: bool,
    anchor: Point,
    current: Point,
    last_hit_uris: Option<Vec<VfsUri>>,
}

/// Interactive file viewport wrapper providing:
/// - Clean single-click selection and state-based double-click opening (zero competing MouseAreas).
/// - Click-and-hold rubber-band (marquee) multi-selection box across Grid, Compact, and List views.
/// - Context-menu right-click targeting the exact item under cursor or empty space.
/// - `Ctrl + MouseWheel` live icon zoom (like KDE Dolphin).
pub struct SelectablePane<'a, Renderer = iced::Renderer> {
    pane_id: PaneId,
    accent: Color,
    ctrl_held: bool,
    content: Element<'a, Message, Theme, Renderer>,
}

impl<'a, Renderer> SelectablePane<'a, Renderer> {
    pub fn new(
        pane_id: PaneId,
        accent: Color,
        ctrl_held: bool,
        content: impl Into<Element<'a, Message, Theme, Renderer>>,
    ) -> Self {
        Self {
            pane_id,
            accent,
            ctrl_held,
            content: content.into(),
        }
    }
}

pub fn selectable_pane<'a>(
    pane_id: PaneId,
    accent: Color,
    ctrl_held: bool,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(SelectablePane::new(pane_id, accent, ctrl_held, content))
}

impl<Renderer> Widget<Message, Theme, Renderer> for SelectablePane<'_, Renderer>
where
    Renderer: renderer::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<DragState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(DragState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        if shell.is_event_captured() {
            return;
        }

        let state = tree.state.downcast_mut::<DragState>();

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(pos) = cursor.position_over(*viewport) else {
                    return;
                };

                let mut items = Vec::new();
                collect_item_rects(&tree.children[0], layout, &mut items);

                state.pressing = true;
                state.dragging = false;
                state.anchor = pos;
                state.current = pos;
                state.last_hit_uris = None;

                if let Some((vis_idx, uri, _)) = items.iter().find(|(_, _, r)| r.contains(pos)) {
                    shell.publish(Message::ClickEntry(self.pane_id, uri.clone(), *vis_idx));
                } else {
                    shell.publish(Message::ClearSelection(self.pane_id));
                }
                shell.capture_event();
            }

            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if !state.pressing {
                    return;
                }
                let Some(raw_pos) = cursor.land().position() else {
                    return;
                };
                let bounds = layout.bounds();
                let clamped = Point::new(
                    raw_pos.x.clamp(bounds.x, bounds.x + bounds.width),
                    raw_pos.y.clamp(bounds.y, bounds.y + bounds.height),
                );
                state.current = clamped;

                let dist =
                    (state.current.x - state.anchor.x).hypot(state.current.y - state.anchor.y);

                if !state.dragging && dist >= DRAG_THRESHOLD {
                    state.dragging = true;
                    state.last_hit_uris = None;
                    shell.publish(Message::MarqueeStart(self.pane_id));
                }

                if state.dragging {
                    let marquee = rect_from_points(state.anchor, state.current);
                    let mut items = Vec::new();
                    collect_item_rects(&tree.children[0], layout, &mut items);

                    let mut hit_uris = Vec::new();
                    let mut last_idx = None;
                    for (vis_idx, uri, rect) in items {
                        if rect.intersection(&marquee).is_some() {
                            hit_uris.push(uri);
                            last_idx = Some(vis_idx);
                        }
                    }

                    if state.last_hit_uris.as_ref() != Some(&hit_uris) {
                        state.last_hit_uris = Some(hit_uris.clone());
                        shell.publish(Message::MarqueeUpdate(self.pane_id, hit_uris, last_idx));
                    }
                    shell.request_redraw();
                    shell.capture_event();
                }
            }

            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.pressing {
                    let was_dragging = state.dragging;
                    state.pressing = false;
                    state.dragging = false;
                    state.last_hit_uris = None;
                    if was_dragging {
                        shell.publish(Message::MarqueeEnd(self.pane_id));
                        shell.request_redraw();
                        shell.capture_event();
                    }
                }
            }

            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                let Some(pos) = cursor.position_over(*viewport) else {
                    return;
                };
                state.pressing = false;
                state.dragging = false;
                state.last_hit_uris = None;

                let mut items = Vec::new();
                collect_item_rects(&tree.children[0], layout, &mut items);

                let hit_idx = items
                    .iter()
                    .find(|(_, _, r)| r.contains(pos))
                    .map(|(vis_idx, _, _)| *vis_idx);
                shell.publish(Message::OpenContextMenuByIndex(self.pane_id, hit_idx));
                shell.capture_event();
            }

            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                if self.ctrl_held && cursor.is_over(*viewport) {
                    let y = match *delta {
                        mouse::ScrollDelta::Lines { y, .. }
                        | mouse::ScrollDelta::Pixels { y, .. } => y,
                    };
                    if y > 0.0 {
                        shell.publish(Message::ZoomIconsIn);
                        shell.capture_event();
                    } else if y < 0.0 {
                        shell.publish(Message::ZoomIconsOut);
                        shell.capture_event();
                    }
                }
            }

            Event::Window(window::Event::Unfocused) if state.pressing || state.dragging => {
                state.pressing = false;
                state.dragging = false;
                state.last_hit_uris = None;
                shell.publish(Message::MarqueeEnd(self.pane_id));
                shell.request_redraw();
            }

            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        renderer_style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            renderer_style,
            layout,
            cursor,
            viewport,
        );

        let state = tree.state.downcast_ref::<DragState>();
        if state.dragging {
            let rect = rect_from_points(state.anchor, state.current);
            if rect.width >= 1.0 && rect.height >= 1.0 {
                let fill = Color {
                    a: 0.22,
                    ..self.accent
                };
                renderer.fill_quad(
                    Quad {
                        bounds: rect,
                        border: Border {
                            color: self.accent,
                            width: 1.5,
                            radius: 2.0.into(),
                        },
                        shadow: Shadow::default(),
                        snap: true,
                    },
                    Background::Color(fill),
                );
            }
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

fn collect_item_rects(tree: &Tree, layout: Layout<'_>, out: &mut Vec<(usize, VfsUri, Rectangle)>) {
    if tree.tag == tree::Tag::of::<ItemMeta>() {
        let meta = tree.state.downcast_ref::<ItemMeta>();
        out.push((meta.visible_idx, meta.uri.clone(), layout.bounds()));
        return;
    }
    for (child_tree, child_layout) in tree.children.iter().zip(layout.children()) {
        collect_item_rects(child_tree, child_layout, out);
    }
}

pub fn rect_from_points(a: Point, b: Point) -> Rectangle {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    let width = (a.x - b.x).abs();
    let height = (a.y - b.y).abs();
    Rectangle {
        x,
        y,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::layout::Node;
    use iced::advanced::widget::Tree;
    use iced::advanced::{Clipboard, Shell};
    use iced::widget::{column, container, row};

    struct DummyRenderer;
    impl renderer::Renderer for DummyRenderer {
        fn start_layer(&mut self, _bounds: Rectangle) {}
        fn end_layer(&mut self) {}
        fn start_transformation(&mut self, _transformation: iced::Transformation) {}
        fn end_transformation(&mut self) {}
        fn fill_quad(&mut self, _quad: Quad, _background: impl Into<Background>) {}
        fn reset(&mut self, _new_bounds: Rectangle) {}
        fn allocate_image(
            &mut self,
            _handle: &iced::widget::image::Handle,
            _callback: impl FnOnce(
                Result<iced::advanced::image::Allocation, iced::advanced::image::Error>,
            ) + Send
            + 'static,
        ) {
        }
    }

    struct DummyClipboard;
    impl Clipboard for DummyClipboard {
        fn read(&self, _kind: iced::advanced::clipboard::Kind) -> Option<String> {
            None
        }
        fn write(&mut self, _kind: iced::advanced::clipboard::Kind, _contents: String) {}
    }

    fn build_test_pane<'a>(
        u0: VfsUri,
        u1: VfsUri,
        ctrl_held: bool,
    ) -> SelectablePane<'a, DummyRenderer> {
        let c0: Element<'a, Message, Theme, DummyRenderer> = container(
            iced::widget::Space::new()
                .width(Length::Fixed(100.0))
                .height(Length::Fixed(100.0)),
        )
        .width(Length::Fixed(100.0))
        .height(Length::Fixed(100.0))
        .into();
        let c1: Element<'a, Message, Theme, DummyRenderer> = container(
            iced::widget::Space::new()
                .width(Length::Fixed(100.0))
                .height(Length::Fixed(100.0)),
        )
        .width(Length::Fixed(100.0))
        .height(Length::Fixed(100.0))
        .into();

        let item0: Element<'a, Message, Theme, DummyRenderer> =
            Element::new(SelectableItem::new(0, u0, c0));
        let item1: Element<'a, Message, Theme, DummyRenderer> =
            Element::new(SelectableItem::new(1, u1, c1));

        let body: Element<'a, Message, Theme, DummyRenderer> = column![
            row![item0, item1].spacing(20).padding(10),
            iced::widget::Space::new()
                .width(Length::Fixed(400.0))
                .height(Length::Fixed(200.0)),
        ]
        .width(Length::Fixed(400.0))
        .height(Length::Fixed(320.0))
        .into();

        SelectablePane::new(
            PaneId::Left,
            Color::from_rgb(0.24, 0.68, 0.91),
            ctrl_held,
            body,
        )
    }

    #[test]
    fn rect_from_points_normalizes_all_drag_directions() {
        let r = rect_from_points(Point::new(200.0, 150.0), Point::new(50.0, 30.0));
        assert_eq!(r.x, 50.0);
        assert_eq!(r.y, 30.0);
        assert_eq!(r.width, 150.0);
        assert_eq!(r.height, 120.0);

        let card_inside = Rectangle {
            x: 80.0,
            y: 40.0,
            width: 100.0,
            height: 100.0,
        };
        let card_outside = Rectangle {
            x: 250.0,
            y: 250.0,
            width: 100.0,
            height: 100.0,
        };
        assert!(card_inside.intersection(&r).is_some());
        assert!(card_outside.intersection(&r).is_none());
    }

    #[test]
    fn selectable_pane_click_marquee_right_click_and_ctrl_zoom() {
        let u0 = VfsUri::from_local_path("/tmp/folder_a");
        let u1 = VfsUri::from_local_path("/tmp/folder_b");
        let mut widget = build_test_pane(u0.clone(), u1.clone(), false);
        let renderer = DummyRenderer;
        let mut clipboard = DummyClipboard;
        let viewport = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 320.0,
        };
        let limits = layout::Limits::new(Size::ZERO, Size::new(400.0, 320.0));
        let mut tree = Tree::new(&widget as &dyn Widget<Message, Theme, DummyRenderer>);
        let node: Node = widget.layout(&mut tree, &renderer, &limits);
        let layout = Layout::new(&node);

        // 1. Simple click on item 0 (at 40, 40) -> emits ClickEntry and stays selected on release.
        let mut msgs = Vec::new();
        {
            let mut shell = Shell::new(&mut msgs);
            widget.update(
                &mut tree,
                &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                layout,
                mouse::Cursor::Available(Point::new(40.0, 40.0)),
                &renderer,
                &mut clipboard,
                &mut shell,
                &viewport,
            );
        }
        {
            let mut shell = Shell::new(&mut msgs);
            widget.update(
                &mut tree,
                &Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                layout,
                mouse::Cursor::Available(Point::new(40.0, 40.0)),
                &renderer,
                &mut clipboard,
                &mut shell,
                &viewport,
            );
        }
        assert_eq!(msgs.len(), 1);
        assert!(matches!(
            &msgs[0],
            Message::ClickEntry(PaneId::Left, uri, 0) if uri == &u0
        ));

        // 2. Press on empty space (5, 200) and drag up-right across both items to (220, 30) -> marquee selects both!
        let mut msgs = Vec::new();
        {
            let mut shell = Shell::new(&mut msgs);
            widget.update(
                &mut tree,
                &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                layout,
                mouse::Cursor::Available(Point::new(5.0, 200.0)),
                &renderer,
                &mut clipboard,
                &mut shell,
                &viewport,
            );
        }
        {
            let mut shell = Shell::new(&mut msgs);
            widget.update(
                &mut tree,
                &Event::Mouse(mouse::Event::CursorMoved {
                    position: Point::new(220.0, 30.0),
                }),
                layout,
                mouse::Cursor::Available(Point::new(220.0, 30.0)),
                &renderer,
                &mut clipboard,
                &mut shell,
                &viewport,
            );
        }
        {
            let mut shell = Shell::new(&mut msgs);
            widget.update(
                &mut tree,
                &Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                layout,
                mouse::Cursor::Available(Point::new(220.0, 30.0)),
                &renderer,
                &mut clipboard,
                &mut shell,
                &viewport,
            );
        }
        assert!(matches!(
            msgs.first(),
            Some(Message::ClearSelection(PaneId::Left))
        ));
        assert!(
            msgs.iter()
                .any(|m| matches!(m, Message::MarqueeStart(PaneId::Left)))
        );
        assert!(msgs.iter().any(|m| matches!(
            m,
            Message::MarqueeUpdate(PaneId::Left, uris, Some(1)) if uris.len() == 2 && uris[0] == u0 && uris[1] == u1
        )));
        assert!(matches!(
            msgs.last(),
            Some(Message::MarqueeEnd(PaneId::Left))
        ));

        // 3. Right-click on item 1 (at 160, 40) -> OpenContextMenuByIndex(Some(1)).
        let mut msgs = Vec::new();
        let mut shell = Shell::new(&mut msgs);
        widget.update(
            &mut tree,
            &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
            layout,
            mouse::Cursor::Available(Point::new(160.0, 40.0)),
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        assert!(matches!(
            msgs.as_slice(),
            [Message::OpenContextMenuByIndex(PaneId::Left, Some(1))]
        ));

        // 4. Ctrl + WheelScrolled up -> ZoomIconsIn.
        let mut zoom_widget = build_test_pane(u0, u1, true);
        let mut msgs = Vec::new();
        let mut shell = Shell::new(&mut msgs);
        zoom_widget.update(
            &mut tree,
            &Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
            }),
            layout,
            mouse::Cursor::Available(Point::new(50.0, 50.0)),
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        assert!(matches!(msgs.as_slice(), [Message::ZoomIconsIn]));
    }
}
