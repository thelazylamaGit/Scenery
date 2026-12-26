//! Looking into a [`Ui`] as it runs: its trees, a node in full, and what
//! moves. What the inspector's panel is made from, and tests and agents
//! read as text.
//!
//! All of it is worked out when asked for. The answers are plain values
//! with nothing borrowed, so they can be kept, compared and sent.

use std::collections::HashMap;
use std::fmt;
use std::time::Duration;

use kurbo::{Insets, Rect, Shape, Vec2};
use scenery_render::Item;
use scenery_ui_style::{Declaration, Part, State, Written};

use super::cascade::Matched;
pub use super::change::SetPropertyError;
pub use super::motion::{MotionKind, Moves};
pub use super::report::{FrameReport, Pass};
use super::{Ui, user_agent};
use crate::Tag;
use crate::flags::Flags;
use crate::node::{NodeId, NodeKind};
use crate::style::{AnimatedValue, Class, Property, Stylesheet, Var};

/// A value a [`Ui`] is moving on its own, from [`Ui::motions`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Motion {
    /// The node it is of.
    pub node: NodeId,
    /// What of the node it moves.
    pub moves: Moves,
    /// How it moves it.
    pub kind: MotionKind,
    /// When it started, a transition's delay included; `None` until the
    /// first frame that shows it. On the clock of [`Ui::motion_time`], as
    /// is `end`.
    pub start: Option<Duration>,
    /// When it ends, if nothing stops it before.
    pub end: Option<Duration>,
    /// The value it started from.
    pub from: AnimatedValue,
    /// The value it ends on.
    pub to: AnimatedValue,
    /// The value in the last frame.
    pub value: AnimatedValue,
}

/// A node and those in it, from [`Ui::inspect_tree`]: parents before
/// children, in order, each with its depth.
///
/// Written as text, a line for each, indented by depth.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Tree {
    /// The nodes, the one asked about first.
    pub nodes: Vec<TreeNode>,
}

/// A node as a [`Tree`] lists it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TreeNode {
    /// The node.
    pub id: NodeId,
    /// How many of the tree's nodes it is in.
    pub depth: usize,
    /// What it is.
    pub kind: NodeKind,
    /// Which element it is, unless it is text or draws itself.
    pub tag: Option<Tag>,
    /// The name of its widget, if it is a custom node.
    pub name: Option<&'static str>,
    /// What it says, if it is text.
    pub text: Option<String>,
    /// Its classes' names in CSS, without the dot, in the order it was
    /// given them.
    pub classes: Vec<&'static str>,
    /// Which part of a component it is, if it is one.
    pub part: Option<Part>,
    /// Its flags: its interaction state, and what it waits to have done
    /// again.
    pub flags: Flags,
    /// Its border box in its window, in logical pixels.
    pub rect: Rect,
    /// Whether it, and all it is in, is there: not `display: none`, and
    /// placed by a frame.
    pub is_there: bool,
    /// How many of its values are [moving](Ui::motions).
    pub motions: usize,
}

/// All there is to say of one node, from [`Ui::inspect`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct NodeReport {
    /// The node, as a [`Tree`] of it alone would list it.
    pub node: TreeNode,
    /// The node it is in, unless it is a root.
    pub parent: Option<NodeId>,
    /// How many nodes are directly in it.
    pub children: usize,
    /// The kinds of events it has handlers for, in the order they were
    /// added; those that run on the way down end in `(capture)`.
    pub handlers: Vec<String>,
    /// Its box.
    pub box_model: BoxModel,
    /// How far what is in it is scrolled, and how far it can be; `None`
    /// if it isn't a scroll container.
    pub scroll: Option<(Vec2, Vec2)>,
    /// Every property, in the table's order, then the variables that hold
    /// in it.
    pub properties: Vec<PropertyReport>,
    /// What of it is moving.
    pub motions: Vec<Motion>,
    /// What it draws of its own, in order: each item of its recording, as
    /// text. Not what is in it, its scrollbars, or a surface's or
    /// field's contents, which are drawn as the window is.
    pub recording: Vec<String>,
    /// How often that was recorded since
    /// [`Ui::report_frames`] asked.
    pub recorded: u32,
}

/// The boxes CSS gives a node, each around the next, in its window and in
/// logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct BoxModel {
    /// Around its margin.
    pub margin: Rect,
    /// Around its border: where it is drawn.
    pub border: Rect,
    /// Inside its border.
    pub padding: Rect,
    /// Inside its padding: where what is in it goes.
    pub content: Rect,
}

/// What a property of a node is, and what set it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PropertyReport {
    /// Its name in CSS; a variable's starts with `--`.
    pub name: String,
    /// The value the last frame showed, as CSS writes it, with lengths in
    /// pixels. Where a transition moves it, that is on the way.
    pub value: String,
    /// All that sets it: the one that wins, then those it goes over, the
    /// nearest to winning first. None if it has its initial value.
    pub settings: Vec<Setting>,
    /// The node it is inherited from, which `settings` are of, if nothing
    /// sets it on this one.
    pub inherited_from: Option<NodeId>,
}

/// Something that sets a property.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Setting {
    /// The value it sets, as CSS writes it, with its variables.
    pub value: String,
    /// Where it is set.
    pub source: Source,
}

/// Where a property is set.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Source {
    /// By a rule of a stylesheet.
    Rule {
        /// Its selector, as written.
        selector: &'static str,
        /// The file it is in: the CSS file, or the Rust one.
        file: &'static str,
        /// The line its selector is on, from 1.
        line: u32,
    },
    /// On the node itself, in Rust.
    Rust,
}

/// A rule, by its sheet and its number there.
pub(super) type RuleAt = (&'static Stylesheet, usize);

/// What a declaration sets.
#[derive(Clone, Copy, PartialEq)]
enum Sets {
    Property(Property),
    Var(Var),
}

impl Ui {
    /// Everything the UI is moving on its own: properties on their way to
    /// a new value, what scrolls on, and edges springing back. Movies
    /// keep their own time, and aren't here.
    pub fn motions(&self) -> impl Iterator<Item = Motion> + '_ {
        self.motions.running(self.clock.motion())
    }

    /// The motion of what `moves` names of `id`, if it is moving.
    #[must_use]
    pub fn motion(&self, id: NodeId, moves: Moves) -> Option<Motion> {
        self.motions().find(|m| m.node == id && m.moves == moves)
    }

    /// The time [`motions`](Self::motions) are at: the last frame's, as
    /// [`set_motion_rate`](Self::set_motion_rate) has it pass.
    #[must_use]
    pub fn motion_time(&self) -> Duration {
        self.clock.motion()
    }

    /// `id` and all in it, as the last [`frame`](Self::frame) left them;
    /// `None` if it was removed. For a whole window, ask about its
    /// [`content`](Self::content).
    ///
    /// ```
    /// use scenery_ui::{ParentBuilder, div, harness::Harness, text};
    ///
    /// let mut harness = Harness::new();
    /// harness.mount(div().child(text("Play")));
    /// harness.frame();
    /// let ui = harness.ui();
    /// let tree = ui.inspect_tree(harness.root()).unwrap();
    /// assert_eq!(tree.nodes[2].text.as_deref(), Some("Play"));
    /// println!("{tree}");
    /// ```
    #[must_use]
    pub fn inspect_tree(&self, id: NodeId) -> Option<Tree> {
        let mut top = self.list_node(id, 0)?;
        top.is_there = self.showed(id);
        let mut nodes = vec![top];
        // Those the walk is in, the last of them the innermost.
        let mut outer = vec![(id, nodes[0].is_there)];
        for id in self.descendants(id).skip(1) {
            let parent = self.parent(id);
            while outer.last().map(|&(id, _)| id) != parent {
                outer.pop();
            }
            let Some(mut node) = self.list_node(id, outer.len())
            else {
                continue;
            };
            node.is_there &= outer.last().is_some_and(|o| o.1);
            outer.push((id, node.is_there));
            nodes.push(node);
        }
        let mut moving = HashMap::new();
        for motion in &self.motions.running {
            *moving.entry(motion.node).or_default() += 1;
        }
        for node in &mut nodes {
            node.motions = moving.get(&node.id).copied().unwrap_or(0);
        }
        Some(Tree { nodes })
    }

    /// `id` as a [`Tree`] of it alone would list it; `None` if it was
    /// removed. For one that isn't drawn whole, such as a panel's.
    #[must_use]
    pub fn inspect_node(&self, id: NodeId) -> Option<TreeNode> {
        let mut node = self.list_node(id, 0)?;
        node.is_there = self.showed(id);
        let moving = self.motions.running.iter();
        node.motions = moving.filter(|m| m.node == id).count();
        Some(node)
    }

    /// `id` as a tree lists it, `depth` down, by itself: whether what it
    /// is in is there isn't looked at, and its motions aren't counted.
    fn list_node(
        &self,
        id: NodeId,
        depth: usize,
    ) -> Option<TreeNode> {
        let place = self.places.get(id.slot())?;
        Some(TreeNode {
            id,
            depth,
            kind: self.kind(id)?,
            tag: self.tag(id),
            name: self.widget_name(id),
            text: self.text(id).map(Into::into),
            classes: self
                .classes(id)
                .iter()
                .map(|c| c.name())
                .collect(),
            part: self.part(id).map(|(_, part)| part),
            flags: self.flags(id)?,
            rect: self.window_rect(id),
            is_there: place.composed != 0 && !place.reach.hidden,
            motions: 0,
        })
    }

    /// Everything there is to say of `id`, as the last
    /// [`frame`](Self::frame) left it; `None` if it was removed.
    ///
    /// Where its properties come from is worked out now, by matching its
    /// rules again as they are now.
    #[must_use]
    pub fn inspect(&self, id: NodeId) -> Option<NodeReport> {
        let node = self.inspect_node(id)?;
        let motions: Vec<_> =
            self.motions().filter(|m| m.node == id).collect();
        let slot = id.slot();
        let handlers = self.handlers[slot].as_deref();
        Some(NodeReport {
            node,
            parent: self.parent(id),
            children: self.children(id).count(),
            handlers: handlers.map_or_else(Vec::new, |handlers| {
                let names = handlers.names();
                names
                    .map(|(name, capture)| match capture {
                        true => format!("{name} (capture)"),
                        false => name.into(),
                    })
                    .collect()
            }),
            box_model: self.box_model(id)?,
            scroll: self.places[slot].scrolls.then(|| {
                let offset = self.scroll_offset(id);
                (offset.unwrap_or_default(), self.scroll_range(id))
            }),
            properties: self.list_properties(id),
            motions,
            recording: self.recordings[slot]
                .iter()
                .flat_map(|recording| recording.items())
                .map(|item| item_words(&item))
                .collect(),
            recorded: self.reporter.as_ref().map_or(0, |reporter| {
                reporter.recorded.get(&id).copied().unwrap_or(0)
            }),
        })
    }

    /// Where `id`'s boxes are, as the last [`frame`](Self::frame) put
    /// them; `None` if it was removed.
    #[must_use]
    pub fn box_model(&self, id: NodeId) -> Option<BoxModel> {
        let border = self.rect(id)?;
        let layout = self.layout.get(id.slot());
        let sides = |s: cephal::Rect<f32>| {
            let [left, top, right, bottom] =
                [s.left, s.top, s.right, s.bottom].map(f64::from);
            Insets::new(left, top, right, bottom)
        };
        // Taken from a box too small for them, none has less than none.
        let inside = |outer: Rect, by: Insets| {
            let inner = outer - by;
            let (x1, y1) =
                (inner.x1.max(inner.x0), inner.y1.max(inner.y0));
            Rect { x1, y1, ..inner }
        };
        let padding = inside(border, sides(layout.border));
        Some(BoxModel {
            // A negative margin has it smaller than the border's.
            margin: border + sides(layout.margin),
            border,
            padding,
            content: inside(padding, sides(layout.padding)),
        })
    }

    fn list_properties(&self, id: NodeId) -> Vec<PropertyReport> {
        let slot = id.slot();
        let boxed = self.shown_box(slot);
        let text = self.shown_text(slot);
        let inherited = &self.inherited[slot];
        // What each node it is in sets, the nearest first, itself before
        // them: worked out as far up as something is still looked for.
        let mut lineage: Vec<(NodeId, Vec<(Sets, Setting)>)> =
            vec![(id, self.settings(id))];
        let mut find = |sets: Sets, inherits: bool| {
            let mut up = 0;
            loop {
                let (at, settings) = &lineage[up];
                let of_it: Vec<_> = settings
                    .iter()
                    .rev()
                    .filter(|(set, _)| *set == sets)
                    .map(|(_, setting)| setting.clone())
                    .collect();
                if !of_it.is_empty() || !inherits {
                    return (of_it, (up > 0).then_some(*at));
                }
                up += 1;
                if up == lineage.len() {
                    let Some(outer) = self.parent(*at) else {
                        return (of_it, None);
                    };
                    lineage.push((outer, self.settings(outer)));
                }
            }
        };
        let mut all = Vec::new();
        let styled = scenery_ui_style::Properties::ALL.iter();
        // No style sets it.
        for property in styled.filter(|p| *p != Property::Overlay) {
            let (settings, inherited_from) =
                find(Sets::Property(property), property.inherits());
            all.push(PropertyReport {
                name: property.name(),
                value: property.computed_css(
                    boxed,
                    text,
                    &inherited.presence,
                ),
                settings,
                inherited_from,
            });
        }
        for (var, value) in inherited.variables() {
            let (settings, inherited_from) =
                find(Sets::Var(var), true);
            all.push(PropertyReport {
                name: format!("--{}", var.name()),
                value: value.to_css(),
                settings,
                inherited_from,
            });
        }
        all
    }

    /// Everything that sets a property of `id`, each over those before:
    /// what the rules it matches do, then its own style.
    fn settings(&self, id: NodeId) -> Vec<(Sets, Setting)> {
        let mut all = Vec::new();
        for (sheet, index) in self.rules_of(id) {
            let source = Self::source((sheet, index));
            for declaration in sheet.rules()[index].declarations {
                all.push(setting(declaration, source.clone()));
            }
        }
        if let Some(declared) = &self.declared[id.slot()] {
            let own = declared.style.holding(self.state_of(id));
            all.extend(own.map(|d| setting(d, Source::Rust)));
        }
        all
    }

    /// The states rules are matched with for `id`.
    fn state_of(&self, id: NodeId) -> State {
        let outer = self.parent(id).map_or(&self.initial, |outer| {
            &self.inherited[outer.slot()]
        });
        self.state(id, outer.disabled)
    }

    /// The rules `id` matches, each over those before, by their sheets
    /// and numbers there.
    pub(super) fn rules_of(&self, id: NodeId) -> Vec<RuleAt> {
        let mut matched = Vec::new();
        self.match_rules(id, self.state_of(id), &mut matched);
        let at = |&(place, rule): &Matched| {
            // Its place ends in its number in its sheet, which is one of
            // these.
            let index = (place & u64::from(u16::MAX)) as usize;
            let root = self.part(id).map(|(root, _)| root);
            let classes = std::iter::once(id)
                .chain(root)
                .flat_map(|id| self.filed_under(id))
                .map(Class::sheet)
                .chain([&user_agent::STYLESHEET]);
            let sheet = self
                .sheets
                .iter()
                .copied()
                .chain(classes)
                .find(|sheet| {
                    let own = sheet.rules().get(index);
                    own.is_some_and(|own| std::ptr::eq(own, rule))
                })
                .expect("a rule a node matches is of its sheets");
            (sheet, index)
        };
        let mut rules: Vec<RuleAt> = matched.iter().map(at).collect();
        // A selector with `:is()` is a rule for each way to match it.
        rules.dedup_by_key(|&mut (sheet, index)| {
            let (_, written) = Self::written((sheet, index));
            (std::ptr::from_ref(sheet), written)
        });
        rules
    }

    /// Where a rule is written.
    fn written((sheet, index): RuleAt) -> (&'static str, Written) {
        sheet
            .source(index)
            .expect("each rule has where it is written")
    }

    /// Where a rule is written, as [`Setting`]s say it.
    pub(super) fn source(rule: RuleAt) -> Source {
        let (file, written) = Self::written(rule);
        Source::Rule {
            selector: written.selector,
            file,
            line: written.line,
        }
    }
}

/// What `item` draws.
fn item_words(item: &Item<'_>) -> String {
    let sized = |name, rect: Rect| format!("{name} {}", Area(rect));
    match item {
        Item::Rect { shape, .. } => sized("rect", shape.rect()),
        Item::Circle { shape, .. } => {
            sized("circle", shape.bounding_box())
        }
        Item::Segment { shape, .. } => {
            sized("line", shape.bounding_box())
        }
        Item::Outline { elements, .. } => {
            sized("path", elements.bounding_box())
        }
        Item::Path { geometry, .. } => {
            sized("path", geometry.bounding_box())
        }
        Item::Glyphs { glyphs, .. } => {
            format!("{} glyphs", glyphs.len())
        }
        Item::BoxShadow { shape, .. } => {
            sized("shadow", shape.rect())
        }
        Item::PushClip { .. } => "clip".into(),
        Item::PopClip => "end of clip".into(),
        Item::PushMask { .. } => "mask".into(),
        Item::PopMask => "end of mask".into(),
        _ => "something else".into(),
    }
}

/// What `declaration`, written at `source`, sets.
fn setting(
    declaration: &Declaration,
    source: Source,
) -> (Sets, Setting) {
    let sets = match declaration {
        Declaration::Var(var, _) => Sets::Var(*var),
        declaration => Sets::Property(
            declaration.sets().expect("only variables have none"),
        ),
    };
    let value = declaration.value_css();
    (sets, Setting { value, source })
}

/// A node's ID as text has it: its slot and how many used it before.
pub(super) struct Short(pub(super) NodeId);

impl fmt::Display for Short {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key = self.0.0;
        write!(f, "#{}v{}", key.index(), key.generation())
    }
}

/// A box as text has it.
pub(super) struct Area(pub(super) Rect);

impl fmt::Display for Area {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(area) = self;
        let round = |v: f64| (v * 100.0).round() / 100.0 + 0.0;
        let [w, h, x, y] =
            [area.width(), area.height(), area.x0, area.y0]
                .map(round);
        write!(f, "{w}×{h} at {x},{y}")
    }
}

/// The states a reader asks about, as CSS and the builders call them.
const STATES: [(Flags, &str); 9] = [
    (Flags::HOVER, "hover"),
    (Flags::ACTIVE, "active"),
    (Flags::FOCUS, "focus"),
    (Flags::FOCUS_VISIBLE, "focus-visible"),
    (Flags::DISABLED, "disabled"),
    (Flags::CHECKED, "checked"),
    (Flags::INDETERMINATE, "indeterminate"),
    (Flags::FOCUSABLE, "focusable"),
    (Flags::FOCUS_SCOPE, "focus-scope"),
];

impl TreeNode {
    /// The names of the states its [`flags`](Self::flags) say it is in,
    /// such as `hover`.
    pub fn states(&self) -> impl Iterator<Item = &'static str> {
        let flags = self.flags;
        STATES
            .into_iter()
            .filter(move |&(flag, _)| flags.contains(flag))
            .map(|(_, name)| name)
    }
}

/// On one line: what it is, its ID, classes, states and box.
impl fmt::Display for TreeNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        /// More of a text than tells it from others is in the way.
        const MOST: usize = 40;
        f.write_str(match self.kind {
            _ if let Some(tag) = self.tag => tag.name(),
            NodeKind::Div => "div",
            NodeKind::Text => "text",
            NodeKind::Custom => "custom",
            NodeKind::Surface => "surface",
            NodeKind::Field => "field",
        })?;
        write!(f, " {}", Short(self.id))?;
        if let Some(name) = self.name {
            write!(f, " {name}")?;
        }
        if let Some(text) = &self.text {
            let start: String = text.chars().take(MOST).collect();
            let more =
                if start.len() < text.len() { "…" } else { "" };
            write!(f, " {start:?}{more}")?;
        }
        for class in &self.classes {
            write!(f, " .{class}")?;
        }
        if let Some(part) = self.part {
            write!(f, " {part}")?;
        }
        for state in self.states() {
            write!(f, " :{state}")?;
        }
        if self.is_there {
            write!(f, " {}", Area(self.rect))?;
        } else {
            f.write_str(" not there")?;
        }
        if self.motions > 0 {
            write!(f, " ({} moving)", self.motions)?;
        }
        Ok(())
    }
}

impl fmt::Display for Tree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for node in &self.nodes {
            let indent = node.depth * 2;
            writeln!(f, "{:indent$}{node}", "")?;
        }
        Ok(())
    }
}

/// In CSS's words, and the scroll offset's.
impl fmt::Display for Moves {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ScrollX => f.write_str("scroll across"),
            Self::ScrollY => f.write_str("scroll down"),
            Self::StretchX => f.write_str("stretch across"),
            Self::StretchY => f.write_str("stretch down"),
            Self::Property(property) => f.write_str(&property.name()),
            Self::Pseudo {
                part,
                instance,
                property,
            } => {
                let name = property.name();
                write!(f, "{name} of {part:?} {instance}")
            }
        }
    }
}

/// On one line: what it moves, from what to what, and when.
impl fmt::Display for Motion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            moves,
            kind,
            from,
            to,
            value,
            ..
        } = self;
        let kind = format!("{kind:?}").to_lowercase();
        write!(f, "{moves}: {value}, {kind} from {from} to {to}")?;
        let ms = |time: Duration| time.as_secs_f64() * 1000.0;
        if let Some(start) = self.start {
            write!(f, ", since {:.1} ms", ms(start))?;
        }
        if let Some(end) = self.end {
            write!(f, ", until {:.1} ms", ms(end))?;
        }
        Ok(())
    }
}

/// Where it is set, a rule as `selector file:line`.
impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rule {
                selector,
                file,
                line,
            } => write!(f, "{selector} {file}:{line}"),
            Self::Rust => f.write_str("set in Rust"),
        }
    }
}

/// A line with its value and where that is from, then one for each
/// setting it goes over.
impl fmt::Display for PropertyReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name, self.value)?;
        if let Some(id) = self.inherited_from {
            write!(f, " (inherited from {})", Short(id))?;
        }
        for (index, setting) in self.settings.iter().enumerate() {
            let Setting { value, source } = setting;
            let word = if index == 0 { "by" } else { "over" };
            write!(f, "\n    {word} {value}  {source}")?;
        }
        Ok(())
    }
}

/// The node, then what is said of it. Of its properties, those something
/// sets, but not the variables it inherits: `properties` has all.
impl fmt::Display for NodeReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{}", self.node)?;
        if let Some(parent) = self.parent {
            write!(f, "  in {}", Short(parent))?;
        } else {
            f.write_str("  a root")?;
        }
        writeln!(f, ", children: {}", self.children)?;
        if !self.handlers.is_empty() {
            writeln!(f, "  handles {}", self.handlers.join(", "))?;
        }
        let BoxModel {
            margin,
            border,
            padding,
            content,
        } = self.box_model;
        for (name, area) in [
            ("margin", margin),
            ("border", border),
            ("padding", padding),
            ("content", content),
        ] {
            writeln!(f, "  {name} box {}", Area(area))?;
        }
        if let Some((at, most)) = self.scroll {
            let (Vec2 { x, y }, Vec2 { x: w, y: h }) = (at, most);
            writeln!(f, "  scrolled {x},{y} of {w},{h}")?;
        }
        for motion in &self.motions {
            writeln!(f, "  moving {motion}")?;
        }
        if !self.recording.is_empty() {
            writeln!(f, "  draws {}", self.recording.join(", "))?;
        }
        if self.recorded > 0 {
            writeln!(f, "  recorded {} times", self.recorded)?;
        }

        for property in &self.properties {
            let passed_down = property.inherited_from.is_some()
                && property.name.starts_with("--");
            if !property.settings.is_empty() && !passed_down {
                writeln!(f, "  {property}")?;
            }
        }
        Ok(())
    }
}
