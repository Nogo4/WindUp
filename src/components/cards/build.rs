//! Turns a card's config into nodes: names looked up, texts measured, mistakes reported.

use anyhow::{anyhow, bail};

use super::source::{Condition, Piece, Sources};
use crate::components::slider::SliderKind;
use crate::config::{
    Align, BlockConfig, BlockLength, ClickAction, FontOverride, Layout, Place, When,
};
use crate::model::ImageId;
use crate::render::*;

/// Gives the picture at a path.
pub type Load<'a> = &'a mut dyn FnMut(&str) -> anyhow::Result<ImageId>;

pub enum Content {
    /// A box of blocks, or a plain shape when it has none.
    Children(Vec<Node>),
    Text(Vec<Piece>),
    /// The cover of what is playing.
    Cover,
    Image(ImageId),
    Gauge(super::source::Value),
    Ring(super::source::Value),
}

pub struct Rule {
    pub conditions: Vec<Condition>,
    pub change: When,
    pub text: Option<Vec<Piece>>,
}

pub struct Node {
    /// Its `children` are in `content`.
    pub block: BlockConfig,
    pub content: Content,
    pub rules: Vec<Rule>,
    pub font: TextStyle,
    /// What dragging its gauge changes, when it can be dragged.
    pub slider: Option<SliderKind>,
    /// What it takes, padding included, when nothing stretches it.
    pub size: Size,
}

impl Node {
    pub fn children(&self) -> &[Node] {
        match &self.content {
            Content::Children(children) => children,
            _ => &[],
        }
    }

    pub fn actions(&self) -> impl Iterator<Item = &ClickAction> {
        let block = &self.block;
        [
            &block.on_click,
            &block.on_right_click,
            &block.on_middle_click,
            &block.on_scroll_up,
            &block.on_scroll_down,
        ]
        .into_iter()
        .flatten()
    }
}

const PICTURE: f32 = 48.0;
const GAUGE: (f32, f32) = (100.0, 6.0);

pub struct Builder<'a> {
    pub sources: Sources,
    pub measurer: &'a dyn TextMeasurer,
    pub load: Load<'a>,
}

impl Builder<'_> {
    /// `path` says where the block is in the card, for the errors.
    pub fn node(
        &mut self,
        mut block: BlockConfig,
        parent: &TextStyle,
        path: &str,
    ) -> anyhow::Result<Node> {
        let at = |e: String| anyhow!("{path}: {e}");
        let shown = [
            block.text.is_some(),
            block.image.is_some(),
            block.gauge.is_some(),
            block.ring.is_some(),
            !block.children.is_empty(),
        ];
        if shown.iter().filter(|s| **s).count() > 1 {
            bail!(
                "{path}: a block shows one thing: `text`, `image`, `gauge`, `ring` or `children`"
            );
        }
        if block.align == Place::Between
            || (block.layout == Layout::Stack && block.justify == Some(Place::Between))
        {
            bail!("{path}: `between` is for the `justify` of a row or a column");
        }
        let font = font(&block.font, parent, block.text_align);

        let mut rules = Vec::new();
        for change in std::mem::take(&mut block.when) {
            let conditions = self.sources.conditions(&change).map_err(at)?;
            let text = match &change.text {
                Some(_) if block.text.is_none() => {
                    bail!("{path}: `when` can only change the `text` of a block that has one")
                }
                Some(text) => Some(self.sources.pieces(text).map_err(at)?),
                None => None,
            };
            rules.push(Rule {
                conditions,
                change,
                text,
            });
        }

        let slider = match (&block.gauge, block.drag) {
            (_, false) => None,
            (Some(value), true) => Some(self.sources.slider(value).map_err(at)?),
            (None, true) => bail!("{path}: only a `gauge` can `drag`"),
        };

        let children = std::mem::take(&mut block.children);
        let (content, inner) = if let Some(text) = &block.text {
            let pieces = self.sources.pieces(text).map_err(at)?;
            // Room for the widest of its texts, so that nothing moves as they change.
            let mut size = Size::default();
            for pieces in std::iter::once(&pieces).chain(rules.iter().flat_map(|r| &r.text)) {
                let widest = self.sources.widest(pieces, &font, self.measurer)?;
                let text = self.measurer.measure(&widest, &font)?;
                size.width = size.width.max(text.width.ceil());
                size.height = size.height.max(text.height.ceil());
            }
            (Content::Text(pieces), size)
        } else if let Some(image) = &block.image {
            let content = if image == "media.cover" {
                self.sources.needs_media = true;
                Content::Cover
            } else {
                Content::Image((self.load)(image).map_err(|e| anyhow!("{path}: {e:#}"))?)
            };
            let size = Size {
                width: PICTURE,
                height: PICTURE,
            };
            (content, size)
        } else if let Some(value) = &block.gauge {
            let value = self.sources.value(value).map_err(at)?;
            let (long, thin) = GAUGE;
            let size = if block.vertical {
                Size {
                    width: thin,
                    height: long,
                }
            } else {
                Size {
                    width: long,
                    height: thin,
                }
            };
            (Content::Gauge(value), size)
        } else if let Some(value) = &block.ring {
            let value = self.sources.value(value).map_err(at)?;
            let size = Size {
                width: PICTURE,
                height: PICTURE,
            };
            (Content::Ring(value), size)
        } else {
            let mut nodes = Vec::new();
            for (i, child) in children.into_iter().enumerate() {
                nodes.push(self.node(child, &font, &format!("{path}, block {}", i + 1))?);
            }
            let size = around(&nodes, block.layout, block.gap);
            (Content::Children(nodes), size)
        };
        let length = |length: BlockLength, content: f32| match length {
            BlockLength::Fixed(value) => value,
            BlockLength::Auto | BlockLength::Fill => content,
        };
        let size = Size {
            width: length(block.width, inner.width + block.padding.horizontal()),
            height: length(block.height, inner.height + block.padding.vertical()),
        };
        let node = Node {
            block,
            content,
            rules,
            font,
            slider,
            size,
        };
        for action in node.actions() {
            if let ClickAction::Control(control) = action {
                self.sources.controls.push(control.topic());
            }
        }
        Ok(node)
    }
}

/// What `nodes` take together.
fn around(nodes: &[Node], layout: Layout, gap: f32) -> Size {
    let gaps = gap * (nodes.len() as f32 - 1.0).max(0.0);
    let widths = nodes.iter().map(|n| n.size.width);
    let heights = nodes.iter().map(|n| n.size.height);
    let widest = widths.clone().fold(0.0, f32::max);
    let tallest = heights.clone().fold(0.0, f32::max);
    match layout {
        Layout::Row => Size {
            width: widths.sum::<f32>() + gaps,
            height: tallest,
        },
        Layout::Column => Size {
            width: widest,
            height: heights.sum::<f32>() + gaps,
        },
        Layout::Stack => Size {
            width: widest,
            height: tallest,
        },
    }
}

fn font(own: &FontOverride, parent: &TextStyle, align: Align) -> TextStyle {
    TextStyle {
        family: own.family.clone().unwrap_or_else(|| parent.family.clone()),
        size: own.size.unwrap_or(parent.size),
        weight: own.weight.unwrap_or(parent.weight),
        align: match align {
            Align::Left => TextAlign::Leading,
            Align::Center => TextAlign::Center,
            Align::Right => TextAlign::Trailing,
        },
    }
}

/// Where each child of `node` goes when `node` is drawn in `rect`.
pub fn arrange(node: &Node, rect: Rect) -> Vec<Rect> {
    let (block, children) = (&node.block, node.children());
    let inner = inside(rect, block);
    let across = |length: BlockLength, natural: f32, room: f32| {
        if length == BlockLength::Fill {
            room
        } else {
            natural
        }
    };
    if block.layout == Layout::Stack {
        return children
            .iter()
            .map(|child| {
                let width = across(child.block.width, child.size.width, inner.width);
                let height = across(child.block.height, child.size.height, inner.height);
                let justify = block.justify.unwrap_or(Place::Center);
                Rect {
                    x: inner.x + aside(justify, inner.width - width),
                    y: inner.y + aside(block.align, inner.height - height),
                    width,
                    height,
                }
            })
            .collect();
    }

    // Rows and columns alike: "main" is along it, "cross" the other way.
    let row = block.layout == Layout::Row;
    let split = |width: f32, height: f32| {
        if row {
            (width, height)
        } else {
            (height, width)
        }
    };
    let (main_room, cross_room) = split(inner.width, inner.height);
    let lengths = |child: &Node| {
        if row {
            (child.block.width, child.block.height)
        } else {
            (child.block.height, child.block.width)
        }
    };
    let fills = children
        .iter()
        .filter(|c| lengths(c).0 == BlockLength::Fill)
        .count();
    let taken: f32 = children
        .iter()
        .filter(|c| lengths(c).0 != BlockLength::Fill)
        .map(|c| split(c.size.width, c.size.height).0)
        .sum();
    let gaps = block.gap * (children.len() as f32 - 1.0).max(0.0);
    let free = (main_room - taken - gaps).max(0.0);
    let (mut position, mut gap) = (0.0, block.gap);
    // Blocks that fill leave nothing to share out.
    if fills == 0 {
        match block.justify.unwrap_or(Place::Start) {
            Place::Between if children.len() > 1 => gap += free / (children.len() - 1) as f32,
            Place::Between => {}
            place => position = aside(place, free),
        }
    }
    children
        .iter()
        .map(|child| {
            let (main, cross) = split(child.size.width, child.size.height);
            let (main_length, cross_length) = lengths(child);
            let main = across(main_length, main, free / fills.max(1) as f32);
            let cross = across(cross_length, cross, cross_room);
            let beside = aside(block.align, cross_room - cross);
            let (x, y) = split(position, beside);
            let (width, height) = split(main, cross);
            position += main + gap;
            Rect {
                x: inner.x + x,
                y: inner.y + y,
                width,
                height,
            }
        })
        .collect()
}

/// `rect` without the block's padding.
pub fn inside(rect: Rect, block: &BlockConfig) -> Rect {
    Rect {
        x: rect.x + block.padding.left,
        y: rect.y + block.padding.top,
        width: (rect.width - block.padding.horizontal()).max(0.0),
        height: (rect.height - block.padding.vertical()).max(0.0),
    }
}

fn aside(place: Place, free: f32) -> f32 {
    match place {
        Place::Start | Place::Between => 0.0,
        // Whole pixels at 100 %: a text or a thin line stays sharp.
        Place::Center => (free / 2.0).round(),
        Place::End => free,
    }
}
