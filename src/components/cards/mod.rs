//! `[[cards]]`: layouts written by the user, made of nested blocks.

mod build;
mod source;

use std::time::Duration;

use anyhow::anyhow;

use super::slider::{Drag, Slider};
use super::{Action, Component, Entrance, Response, Widget};
use crate::config::{BlockLength, CardConfig, ClickAction, FontConfig, Length, Sides};
use crate::model::{Control, ImageId, MouseButton, State, Topic};
use crate::render::*;
pub use build::Load;
use build::{Builder, Content, Node, arrange, inside};
use source::{Condition, Sources};

const DEFAULT_THICKNESS: f32 = 6.0;

const DEFAULT_FOREGROUND: Color = Color::rgba(0xff, 0xff, 0xff, 1.0);

pub struct Card {
    root: Node,
    sources: Sources,
    topics: &'static [Topic],
    cover: Option<ImageId>,
    /// Where the pointer is on the layer.
    pointer: Option<(f32, f32)>,
    drag: Option<Drag>,
}

impl Card {
    /// `index` tells cards without a name apart in the logs. `load` gives the picture at a
    /// path.
    pub fn component(
        config: CardConfig,
        index: usize,
        measurer: &dyn TextMeasurer,
        load: Load,
    ) -> anyhow::Result<Component> {
        let name = if config.name.is_empty() {
            format!("card {}", index + 1)
        } else {
            format!("card `{}`", config.name)
        };
        if [config.width, config.height].contains(&BlockLength::Fill) {
            return Err(anyhow!(
                "{name}: only a block inside a card can `fill`, a card needs a size or \"auto\""
            ));
        }
        let default = FontConfig::default();
        let font = TextStyle {
            family: default.family,
            size: default.size,
            weight: default.weight,
            align: TextAlign::Leading,
        };
        let mut builder = Builder {
            sources: Sources::new(&config),
            measurer,
            load,
        };
        let root = builder.node(config.block(), &font, &name)?;
        let sources = builder.sources;
        sources
            .check_labels(&config.labels)
            .map_err(|e| anyhow!("{name}: {e}"))?;
        let card = Self {
            // Built once per card, which lives as long as WindUp, like the bar's.
            topics: Box::leak(sources.topics().into()),
            root,
            sources,
            cover: None,
            pointer: None,
            drag: None,
        };
        Ok(Component {
            name,
            position: config.position,
            margin: Sides::all(config.margin),
            offset: config.offset,
            outset: card.outset(),
            width: Length::Auto,
            height: Length::Auto,
            entrance: Some(Entrance {
                duration: Duration::from_millis(config.animation.duration),
                easing: config.animation.easing,
            }),
            retreat: None,
            widget: Box::new(card),
        })
    }

    /// The room every shadow needs around the card, those of inner blocks and of `when`
    /// included.
    fn outset(&self) -> Sides {
        fn visit(node: &Node, rect: Rect, card: Rect, room: &mut Sides) {
            let changes = node.rules.iter().filter_map(|r| r.change.shadow);
            for shadow in node.block.shadow.into_iter().chain(changes) {
                let [top, right, bottom, left] = shadow.reach();
                room.top = room.top.max(card.y - rect.y + top);
                room.left = room.left.max(card.x - rect.x + left);
                room.right = room
                    .right
                    .max(rect.x + rect.width + right - card.x - card.width);
                room.bottom = room
                    .bottom
                    .max(rect.y + rect.height + bottom - card.y - card.height);
            }
            for (child, rect) in node.children().iter().zip(arrange(node, rect)) {
                visit(child, rect, card, room);
            }
        }
        let size = self.natural_size();
        let card = Rect {
            x: 0.0,
            y: 0.0,
            width: size.width,
            height: size.height,
        };
        let mut room = Sides::default();
        visit(&self.root, card, card, &mut room);
        room
    }

    /// The rules of `node` that hold, the one that wins first.
    fn rules<'a>(&'a self, node: &'a Node, rect: Rect) -> impl Iterator<Item = &'a build::Rule> {
        let hovered = self.pointer.is_some_and(|(x, y)| rect.contains(x, y));
        node.rules.iter().rev().filter(move |rule| {
            rule.conditions
                .iter()
                .all(|condition| self.sources.holds(condition, hovered))
        })
    }

    fn visible(&self, node: &Node, rect: Rect) -> bool {
        self.rules(node, rect)
            .find_map(|rule| rule.change.visible)
            .unwrap_or(true)
    }

    fn draw(&self, node: &Node, rect: Rect, foreground: Paint, scene: Scene) -> Scene {
        if !self.visible(node, rect) {
            return scene;
        }
        let block = &node.block;
        let pick = |of: fn(&crate::config::When) -> Option<Paint>| {
            self.rules(node, rect).find_map(|rule| of(&rule.change))
        };
        let foreground = pick(|w| w.foreground)
            .or(block.foreground)
            .unwrap_or(foreground);
        let frame = Frame {
            background: pick(|w| w.background).or(block.background),
            border: pick(|w| w.border).or(block.border),
            border_width: self
                .rules(node, rect)
                .find_map(|r| r.change.border_width)
                .unwrap_or(block.border_width),
            corners: block.radius,
            shadow: self
                .rules(node, rect)
                .find_map(|r| r.change.shadow)
                .or(block.shadow),
        };
        let inner = inside(rect, block);
        let track = pick(|w| w.track).unwrap_or(block.track);
        let fill = pick(|w| w.fill).unwrap_or(block.fill);
        let share = |value| (self.sources.number(value).unwrap_or(0.0) / block.max).clamp(0.0, 1.0);
        // A picture covers the background: its border goes over it.
        let picture = match &node.content {
            Content::Cover => self.cover,
            Content::Image(id) => Some(*id),
            _ => None,
        };
        if let Some(id) = picture {
            let under = Frame {
                border: None,
                ..frame
            };
            let over = Frame {
                background: None,
                shadow: None,
                ..frame
            };
            let picture = DrawCommand::Image {
                id,
                rect: inner,
                corners: block.radius,
                fit: block.fit,
            };
            return scene
                .framed(rect, &under)
                .command(picture)
                .framed(rect, &over);
        }
        let mut scene = scene.framed(rect, &frame);
        match &node.content {
            Content::Cover | Content::Image(_) => {}
            Content::Text(pieces) => {
                let pieces = self
                    .rules(node, rect)
                    .find_map(|rule| rule.text.as_ref())
                    .unwrap_or(pieces);
                let text = self.sources.text(pieces);
                scene = scene.text(text, inner, node.font.clone(), foreground);
            }
            Content::Gauge(value) => {
                let share = match self.drag {
                    // The layout never moves: the place tells which gauge is held.
                    Some(drag) if node.slider.is_some() && drag.slider.track == inner => drag.share,
                    _ => share(*value),
                };
                scene = scene.rounded_rect(inner, block.radius, track);
                let filled = if block.vertical {
                    let height = inner.height * share;
                    Rect {
                        y: inner.y + inner.height - height,
                        height,
                        ..inner
                    }
                } else {
                    Rect {
                        width: inner.width * share,
                        ..inner
                    }
                };
                if share > 0.0 {
                    scene = scene.rounded_rect(filled, block.radius, fill);
                }
            }
            Content::Ring(value) => {
                let sweep = block.sweep.min(360.0);
                let arc = |sweep: f32, paint: Paint| DrawCommand::Arc {
                    rect: inner,
                    start: block.start,
                    sweep,
                    width: block.thickness.unwrap_or(DEFAULT_THICKNESS),
                    paint,
                };
                scene = scene.command(arc(sweep, track));
                let share = share(*value);
                if share > 0.0 {
                    scene = scene.command(arc(sweep * share, fill));
                }
            }
            Content::Children(children) => {
                for (child, rect) in children.iter().zip(arrange(node, rect)) {
                    scene = self.draw(child, rect, foreground, scene);
                }
            }
        }
        scene
    }

    /// The blocks in sight and where they are, from the back to the front.
    fn in_sight(&self, area: Rect) -> Vec<(&Node, Rect)> {
        let mut blocks = Vec::new();
        let mut next = vec![(&self.root, area)];
        while let Some((node, rect)) = next.pop() {
            if !self.visible(node, rect) {
                continue;
            }
            blocks.push((node, rect));
            let children = node.children().iter().zip(arrange(node, rect));
            // Taken from the end: the first child must come out first.
            next.extend(children.rev());
        }
        blocks
    }

    /// Which of the blocks that react to the pointer it is over.
    fn hovered(&self, area: Rect) -> Vec<bool> {
        fn visit(node: &Node, rect: Rect, (x, y): (f32, f32), hovered: &mut Vec<bool>) {
            if node.reacts() {
                hovered.push(rect.contains(x, y));
            }
            for (child, rect) in node.children().iter().zip(arrange(node, rect)) {
                visit(child, rect, (x, y), hovered);
            }
        }
        let mut hovered = Vec::new();
        // Nowhere rather than no list: the same length whatever the pointer does.
        let pointer = self.pointer.unwrap_or((f32::NAN, f32::NAN));
        visit(&self.root, area, pointer, &mut hovered);
        hovered
    }

    /// What a click or a turn of the wheel does: the front-most block under the pointer that
    /// reacts to it decides.
    fn target(&self, area: Rect, input: LayerInput) -> Option<ClickAction> {
        self.in_sight(area)
            .into_iter()
            .rev()
            .filter(|(_, rect)| rect.contains(input.x, input.y))
            .find_map(|(node, _)| node.action(input.kind))
            .cloned()
    }

    /// The gauge that a press at this place grabs.
    fn slider(&self, area: Rect, x: f32, y: f32) -> Option<Slider> {
        let blocks = self.in_sight(area);
        let release = InputKind::Release(MouseButton::Left);
        let button = blocks
            .iter()
            .rev()
            .find(|(node, rect)| rect.contains(x, y) && node.action(release).is_some())
            .map(|(_, rect)| *rect);
        blocks.iter().rev().find_map(|(node, rect)| {
            let slider = Slider {
                kind: node.slider?,
                track: inside(*rect, &node.block),
                vertical: node.block.vertical,
                max: node.block.max,
            };
            // A gauge is grabbed from around it too, but not through a button next to it. A
            // box that reacts to clicks leaves the gauges in it alone.
            let free = button.is_none_or(|button| encloses(button, slider.track));
            (slider.near(x, y) && free).then_some(slider)
        })
    }

    /// Moves the gauge held. The outer `None` when the input is not about a gauge.
    fn drag(&mut self, input: LayerInput, area: Rect) -> Option<Option<Control>> {
        if input.kind == InputKind::Press(MouseButton::Left)
            && let Some(slider) = self.slider(area, input.x, input.y)
        {
            let (drag, control) = Drag::start(slider, input.x, input.y);
            self.drag = Some(drag);
            return Some(control);
        }
        let drag = self.drag.as_mut()?;
        match input.kind {
            InputKind::Move => Some(drag.follow(input.x, input.y)),
            InputKind::Release(MouseButton::Left) => self.drag.take().map(Drag::end),
            // The pointer was taken away: nothing was dropped.
            InputKind::Leave => {
                self.drag = None;
                Some(None)
            }
            _ => None,
        }
    }
}

fn encloses(outer: Rect, inner: Rect) -> bool {
    outer.x <= inner.x
        && outer.y <= inner.y
        && outer.x + outer.width >= inner.x + inner.width
        && outer.y + outer.height >= inner.y + inner.height
}

impl Node {
    fn reacts(&self) -> bool {
        self.rules
            .iter()
            .any(|rule| rule.conditions.contains(&Condition::Hover))
    }

    fn action(&self, input: InputKind) -> Option<&ClickAction> {
        let block = &self.block;
        match input {
            InputKind::Release(MouseButton::Left) => block.on_click.as_ref(),
            InputKind::Release(MouseButton::Right) => block.on_right_click.as_ref(),
            InputKind::Release(MouseButton::Middle) => block.on_middle_click.as_ref(),
            InputKind::Scroll(Wheel::Up) => block.on_scroll_up.as_ref(),
            InputKind::Scroll(Wheel::Down) => block.on_scroll_down.as_ref(),
            _ => None,
        }
    }

    fn interactive(&self) -> bool {
        self.reacts()
            || self.slider.is_some()
            || self.actions().next().is_some()
            || self.children().iter().any(Node::interactive)
    }
}

impl Widget for Card {
    fn subscriptions(&self) -> &'static [Topic] {
        self.topics
    }

    fn natural_size(&self) -> Size {
        Size {
            width: self.root.size.width.ceil(),
            height: self.root.size.height.ceil(),
        }
    }

    fn blocks(&self, area: Rect) -> Vec<(Vec<usize>, Rect)> {
        fn visit(node: &Node, rect: Rect, path: &[usize], blocks: &mut Vec<(Vec<usize>, Rect)>) {
            let children = node.children().iter().zip(arrange(node, rect));
            for (index, (child, rect)) in children.enumerate() {
                let path = [path, &[index]].concat();
                blocks.push((path.clone(), rect));
                visit(child, rect, &path, blocks);
            }
        }
        let mut blocks = Vec::new();
        visit(&self.root, area, &[], &mut blocks);
        blocks
    }

    fn update(&mut self, state: &State) -> bool {
        let mut changed = self.sources.update(state);
        if self.sources.needs_media {
            let cover = state.current_media().and_then(|session| session.cover);
            changed |= cover != self.cover;
            self.cover = cover;
        }
        changed
    }

    fn render(&self, area: Rect) -> Scene {
        self.draw(&self.root, area, DEFAULT_FOREGROUND.into(), Scene::new())
    }

    fn interactive(&self) -> bool {
        // Hidden, the card lets clicks through. Hovering does not count: it needs the pointer.
        let visible = self.root.rules.iter().rev().filter(|rule| {
            let mut conditions = rule.conditions.iter();
            conditions.all(|condition| self.sources.holds(condition, false))
        });
        let visible = visible.filter_map(|rule| rule.change.visible).next();
        visible.unwrap_or(true) && self.root.interactive()
    }

    fn pointer(&mut self, input: LayerInput, area: Rect) -> Response {
        if !input.kind.is_pointer() {
            return Response::default();
        }
        let before = self.hovered(area);
        self.pointer = (input.kind != InputKind::Leave).then_some((input.x, input.y));
        if let Some(control) = self.drag(input, area) {
            return Response {
                redraw: true,
                action: control.map(Action::Control),
                ..Response::default()
            };
        }
        let action = self.target(area, input);
        Response {
            redraw: self.hovered(area) != before,
            action: action.map(Action::from),
            ..Response::default()
        }
    }
}

#[cfg(test)]
mod tests;
