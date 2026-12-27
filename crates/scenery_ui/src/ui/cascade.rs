//! Which rules of which stylesheets a node matches, and what to restyle
//! when that may have changed.
//!
//! Each class, and each element a sheet names, knows the rules filed under it and which classes' rules ask
//! for it on a node around them, so a node looks at few rules, and a
//! change reaches only nodes some rule connects to it.

use scenery_ui_style::{
    ClassInfo, Compound, Media, Named, Part, Properties,
    PseudoElement, Relation, Rule, State, UNLAYERED, Viewing,
};

use super::component::Component;
use super::{NodeId, Ui, WindowId, top};
use crate::flags::Flags;
use crate::node::{Node, first_that};
use crate::style::{Class, ColorScheme, Style, Stylesheet};

/// What a node is styled with itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Declared {
    pub(super) style: Style,
    pub(super) classes: Vec<Class>,
    /// The properties whose values changed, while
    /// [`PROPERTIES`](Flags::PROPERTIES) is set.
    pub(super) changed: Properties,
    /// What makes it a component or a part of one: most are neither.
    pub(super) component: Option<Box<Component>>,
}

impl Declared {
    /// As a node keeps it: most have neither.
    pub(super) fn boxed(
        style: Style,
        classes: Vec<Class>,
    ) -> Option<Box<Self>> {
        let styled = !style.is_empty() || !classes.is_empty();
        styled.then(|| {
            Box::new(Self {
                style,
                classes,
                changed: Properties::NONE,
                component: None,
            })
        })
    }
}

/// A rule a node matches, after its [`place`].
pub(super) type Matched = (u64, &'static Rule);

/// The place in the cascade of rule `index` of the sheet that is `order`
/// among a node's: those over others are higher.
///
/// Rules in no `@layer` go over all that are in one, then the more
/// specific, then the later sheet's, then the later in the sheet. As a
/// layer belongs to its sheet, those in layers go by their sheets first,
/// then their layers. It ends in the `index`, whichever it is.
fn place(rule: &Rule, order: usize, index: u16) -> u64 {
    let order = order as u64;
    let specificity = u64::from(rule.specificity);
    let place = if rule.layer == UNLAYERED {
        1 << 63 | specificity << 48 | order << 16
    } else {
        order << 40 | u64::from(rule.layer) << 24 | specificity << 16
    };
    place | u64::from(index)
}

/// Whether rule `index` of `sheet` asks for a class, and not only for
/// elements, attributes and states.
fn names_class(sheet: &'static Stylesheet, index: u16) -> bool {
    let rule = &sheet.rules()[usize::from(index)];
    let around = rule.around.iter().map(|(_, part)| part);
    around
        .chain([&rule.subject])
        .flat_map(|part| part.classes)
        .any(|&index| Class::new(sheet, index).is_class())
}

/// The states in `flags`.
fn state(flags: Flags) -> State {
    [
        (Flags::HOVER, State::HOVER),
        (Flags::ACTIVE, State::ACTIVE),
        (Flags::FOCUS_VISIBLE, State::FOCUS_VISIBLE),
        (Flags::DISABLED, State::DISABLED),
        (Flags::INTEREST_SOURCE, State::INTEREST_SOURCE),
        (Flags::INTEREST_TARGET, State::INTEREST_TARGET),
        (Flags::CHECKED, State::CHECKED),
        (Flags::INDETERMINATE, State::INDETERMINATE),
    ]
    .into_iter()
    .filter(|&(flag, _)| flags.contains(flag))
    .fold(top::state(flags), |all, (_, state)| all | state)
}

/// What rules are being looked for.
#[derive(Clone, Copy)]
struct Sought {
    /// The node whose classes they are of, and its state.
    id: NodeId,
    state: State,
    /// What of the node they style, if not itself.
    pseudo: Option<PseudoElement>,
    /// The part of the component `id` that they style, if they don't `id`:
    /// its node, that one's state and which part it is.
    part: Option<(NodeId, State, Part)>,
}

impl Ui {
    /// Applies the rules of `sheet` that name no class to every window:
    /// `:root`, as theme tokens are set, and elements, such as `h1`. Its
    /// classes need no adding.
    ///
    /// ```
    /// use scenery_ui::Ui;
    ///
    /// mod theme {
    ///     scenery_ui::css!(
    ///         ":root { --card: #16181d; } .light { --card: #f6f7f9; }"
    ///     );
    /// }
    ///
    /// let mut ui = Ui::new();
    /// ui.add_stylesheet(&theme::STYLESHEET);
    /// let window = ui.add_window();
    /// // To switch themes, give the root a class.
    /// ui.set_class(ui.content(window), theme::light, true);
    /// ```
    ///
    /// ```
    /// use scenery_ui::{ParentBuilder, Ui, h1};
    ///
    /// mod base {
    ///     scenery_ui::css!(
    ///         "@layer base { h1 { font-size: 24px; } }"
    ///     );
    /// }
    ///
    /// let mut ui = Ui::new();
    /// ui.add_stylesheet(&base::STYLESHEET);
    /// let window = ui.add_window();
    /// ui.mount(ui.content(window), h1().child("Settings"))?;
    /// # Ok::<_, scenery_ui::TreeError>(())
    /// ```
    ///
    /// Rules for elements reach those in components too. In a `@layer`, as
    /// here, they go under any class's, a component's included.
    ///
    /// Where two sheets' such rules are as specific as each other, the
    /// one added later wins. Adding a sheet again does nothing.
    pub fn add_stylesheet(&mut self, sheet: &'static Stylesheet) {
        if self.sheets.contains(&sheet) {
            return;
        }
        self.sheets.push(sheet);
        self.uses_starting |= !sheet.root().starting.is_empty();
        self.named_sheets.retain(|used| *used != sheet);
        self.use_sheet(sheet);
        #[cfg(feature = "hot-reload")]
        if let Some(reloader) = &mut self.reloader {
            reloader.watch(sheet);
        }
        for root in self.roots() {
            self.mark(root, Flags::STYLE);
            if !sheet.named().is_empty() {
                self.restyle_classed(root, |c| c.sheet() == sheet);
            }
        }
    }

    /// Notes `sheet`, which was added or whose class a node has, if it has
    /// rules for elements or attributes, or by what is in a node.
    fn use_sheet(&mut self, sheet: &'static Stylesheet) {
        self.has.use_sheet(sheet);
        if sheet.named().is_empty()
            || self.named_sheets.contains(&sheet)
        {
            return;
        }
        for &(_, index) in sheet.named() {
            let info = Class::new(sheet, index).info();
            self.uses_media |= info.media;
            self.uses_starting |= !info.starting.is_empty();
        }
        self.named_sheets.push(sheet);
    }

    /// What rules for the element `id` is, and the attribute it has, are
    /// filed under, in each sheet that names them.
    fn named_classes(
        &self,
        id: NodeId,
    ) -> impl Iterator<Item = Class> + '_ {
        let tag = self.nodes.get(id.0).and_then(|node| node.tag);
        let tag = tag.map(Named::Tag);
        self.named_sheets.iter().flat_map(move |sheet| {
            let tagged = tag.and_then(|tag| sheet.filed_for(tag));
            let invokes = sheet
                .filed_for(Named::InterestFor)
                .filter(|_| self.has_interest_for(id));
            tagged.into_iter().chain(invokes)
        })
    }

    /// All that rules `id` may match are filed under: its classes, then
    /// its element and attribute.
    pub(super) fn filed_under(
        &self,
        id: NodeId,
    ) -> impl Iterator<Item = Class> + '_ {
        let classes = self.classes_at(id.slot()).iter().copied();
        classes.chain(self.named_classes(id))
    }

    /// Has `sheet` say what `now` does, and marks the nodes it styles.
    #[cfg(any(feature = "hot-reload", feature = "devtools"))]
    pub(super) fn replace_sheet(
        &mut self,
        sheet: &'static Stylesheet,
        now: scenery_ui_style::Reread,
    ) {
        sheet.replace(now);
        let contents = now.contents;
        self.uses_media |= contents.classes.iter().any(|c| c.media);
        let mut classes =
            contents.classes.iter().chain([contents.root]);
        self.uses_starting |= classes.any(|c| !c.starting.is_empty());
        self.use_sheet(sheet);
        for root in self.roots() {
            if self.sheets.contains(&sheet) {
                self.mark(root, Flags::STYLE);
            }
            self.restyle_classed(root, |c| c.sheet() == sheet);
        }
    }

    /// Gives `id` the class, after those it has, or takes it away.
    /// Returns whether `id` is live.
    ///
    /// Only `id`, and the nodes in it that some rule styles by this
    /// class around them, are styled again.
    pub fn set_class(
        &mut self,
        id: NodeId,
        class: Class,
        on: bool,
    ) -> bool {
        if !self.contains(id) {
            return false;
        }
        if self.has_class(id, class) == on {
            return true;
        }
        let declared =
            self.declared[id.slot()].get_or_insert_default();
        if on {
            declared.classes.push(class);
            self.use_class(class);
        } else {
            declared.classes.retain(|c| *c != class);
        }
        self.mark(id, Flags::STYLE);
        self.mark_parts(id);
        self.restyle_inside(id, class);
        self.inside_changed(self.parent(id), None);
        #[cfg(debug_assertions)]
        if on {
            self.check_parts(id, class);
        }
        true
    }

    /// Notes what giving a node `class` means for the rest of the UI.
    pub(super) fn use_class(&mut self, class: Class) {
        self.uses_media |= class.info().media;
        self.uses_starting |= !class.info().starting.is_empty();
        self.use_sheet(class.sheet());
        #[cfg(feature = "hot-reload")]
        if let Some(reloader) = &mut self.reloader {
            reloader.watch(class.sheet());
        }
    }

    /// Whether `id` is live and has the class.
    #[must_use]
    pub fn has_class(&self, id: NodeId, class: Class) -> bool {
        self.classes(id).contains(&class)
    }

    /// The classes `id` has, in the order it was given them; none if it
    /// was removed.
    #[must_use]
    pub fn classes(&self, id: NodeId) -> &[Class] {
        if !self.contains(id) {
            return &[];
        }
        self.classes_at(id.slot())
    }

    fn classes_at(&self, slot: usize) -> &[Class] {
        match &self.declared[slot] {
            Some(declared) => &declared.classes,
            None => &[],
        }
    }

    /// What CSS's pseudo-classes say of `id` in the style pass, when what
    /// is around it is already resolved.
    pub(super) fn state(&self, id: NodeId, disabled: bool) -> State {
        let Some(node) = self.nodes.get(id.0) else {
            return State::NONE;
        };
        let mut state = state(node.flags());
        if disabled {
            state |= State::DISABLED;
        }
        if node.is_root {
            return state | State::ROOT;
        }
        let alone = |step: fn(&Node) -> Option<NodeId>| {
            let sibling = Node::is_sibling;
            first_that(&self.nodes, sibling, step(node), step)
                .is_none()
        };
        if alone(|n| n.prev_sibling) {
            state |= State::FIRST_CHILD;
        }
        if alone(|n| n.next_sibling) {
            state |= State::LAST_CHILD;
        }
        state
    }

    /// Lists the rules `id` matches in `state`, each over those before.
    pub(super) fn match_rules(
        &self,
        id: NodeId,
        state: State,
        matched: &mut Vec<Matched>,
    ) {
        self.match_target(id, (state, None), matched);
    }

    /// Match the owner as usual, keeping its parts in separate cascades.
    pub(super) fn match_target(
        &self,
        id: NodeId,
        target: (State, Option<PseudoElement>),
        matched: &mut Vec<Matched>,
    ) {
        matched.clear();
        self.gather(
            id,
            target,
            |filed| [filed.rules, filed.parts],
            matched,
        );
        if target.1.is_none() {
            self.match_defaults(id, target.0, matched);
        }
        matched.sort_unstable_by_key(|&(place, _)| place);
    }

    /// Lists the rules `target` of `id` matches with those in
    /// `@starting-style`, each over those before. Returns whether there
    /// are any of the latter; if not, `matched` isn't to be used.
    pub(super) fn match_starting(
        &self,
        id: NodeId,
        target: (State, Option<PseudoElement>),
        matched: &mut Vec<Matched>,
    ) -> bool {
        matched.clear();
        self.gather(id, target, |filed| [filed.starting; 2], matched);
        if matched.is_empty() {
            return false;
        }
        self.gather(
            id,
            target,
            |filed| [filed.rules, filed.parts],
            matched,
        );
        if target.1.is_none() {
            self.match_defaults(id, target.0, matched);
        }
        matched.sort_unstable_by_key(|&(place, _)| place);
        true
    }

    /// Adds the rules `id` matches, of those `filed` picks from what is
    /// under each of its classes, in no order: its own, then, if it is a
    /// part of a component, those that reach it from there.
    #[inline]
    fn gather(
        &self,
        id: NodeId,
        target: (State, Option<PseudoElement>),
        filed: impl Fn(&'static ClassInfo) -> [&'static [u16]; 2],
        matched: &mut Vec<Matched>,
    ) {
        self.gather_of(id, target, None, |c| filed(c)[0], matched);
        let part = self.part_at(id.slot());
        if part.is_some() {
            self.gather_of(
                id,
                target,
                part,
                |c| filed(c)[1],
                matched,
            );
        }
    }

    /// Adds the rules `id` matches under its own classes, or as `part`
    /// under its component's.
    #[inline]
    fn gather_of(
        &self,
        id: NodeId,
        target: (State, Option<PseudoElement>),
        part: Option<(NodeId, Part)>,
        filed: impl Fn(&'static ClassInfo) -> &'static [u16],
        matched: &mut Vec<Matched>,
    ) {
        let (state, classes, first) = match part {
            None => (target.0, self.classes_at(id.slot()), 0),
            Some((root, _)) => {
                let disabled = self.inherited[root.slot()].disabled;
                (
                    self.state(root, disabled),
                    self.classes_at(root.slot()),
                    // Those from outside go over the part's own, as on
                    // the web.
                    self.sheets.len()
                        + self.named_sheets.len()
                        + self.classes_at(id.slot()).len(),
                )
            }
        };
        let sheets: &[&Stylesheet] = if state.contains(State::ROOT) {
            &self.sheets
        } else {
            &[]
        };
        let id_of = part.map_or(id, |(root, _)| root);
        let mut named = self.named_classes(id_of).peekable();
        if classes.is_empty()
            && sheets.is_empty()
            && named.peek().is_none()
        {
            return;
        }
        let sought = Sought {
            id: id_of,
            state,
            pseudo: target.1,
            part: part.map(|(_, part)| (id, target.0, part)),
        };
        for (order, sheet) in sheets.iter().enumerate() {
            let rules = filed(sheet.root());
            self.match_filed(sought, sheet, rules, order, matched);
        }
        // Those that name elements or attributes, and then a node's own, in the order it
        // was given their classes.
        let after = sheets.len() + self.named_sheets.len();
        let by_class = |sheet| {
            let at = classes.iter().position(|c| c.sheet() == sheet);
            at.map(|at| after + at)
        };
        for class in named {
            let rules = filed(class.info());
            if rules.is_empty() {
                continue;
            }
            let sheet = class.sheet();
            // One place for all of a sheet, for its layers to be in order.
            let order = by_class(sheet).or_else(|| {
                let mut used = self.named_sheets.iter();
                used.position(|used| *used == sheet)
                    .map(|at| sheets.len() + at)
            });
            let order = first + order.unwrap_or_default();
            let mut find = |rules: &[u16]| {
                self.match_filed(
                    sought, sheet, rules, order, matched,
                );
            };
            if self.sheets.contains(&sheet) {
                find(rules);
                continue;
            }
            // Not for every such node, as the sheet wasn't added.
            for index in rules {
                if names_class(sheet, *index) {
                    find(&[*index]);
                }
            }
        }
        for class in classes {
            let rules = filed(class.info());
            if rules.is_empty() {
                continue;
            }
            // Sheets have no order of their own. A node's are in the
            // order it was given their classes, so what a widget is
            // given last can change how it comes.
            let sheet = class.sheet();
            let order = sheets
                .iter()
                .position(|s| *s == sheet)
                .or_else(|| by_class(sheet));
            let order = first + order.unwrap_or_default();
            self.match_filed(sought, sheet, rules, order, matched);
        }
    }

    /// Adds those of `rules`, of `sheet`, that `id` matches.
    fn match_filed(
        &self,
        sought: Sought,
        sheet: &'static Stylesheet,
        rules: &[u16],
        order: usize,
        matched: &mut Vec<Matched>,
    ) {
        let id = sought.id;
        for &index in rules {
            let rule = &sheet.rules()[usize::from(index)];
            let applies = rule.pseudo == sought.pseudo
                && match (rule.part, sought.part) {
                    (None, None) => true,
                    (Some(asked), Some((node, state, part))) => {
                        part.is(asked.part)
                            && self.is(node, state, sheet, &asked.own)
                    }
                    _ => false,
                };
            if applies
                && self.is(id, sought.state, sheet, &rule.subject)
                && rule.media.matches(self.viewing(id, rule))
                && self.is_in(id, sheet, rule.around)
            {
                matched.push((place(rule, order, index), rule));
            }
        }
    }

    /// Whether `id`, in `state`, is what one part of a selector asks for.
    pub(super) fn is(
        &self,
        id: NodeId,
        state: State,
        sheet: &'static Stylesheet,
        part: &'static Compound,
    ) -> bool {
        let declared = self.declared[id.slot()].as_deref();
        let has = |&index: &u16| {
            declared.is_some_and(|node| node.has(sheet, index))
                || self.is_named(id, Class::new(sheet, index))
        };
        state.contains(part.state)
            && !state.intersects(part.not_state)
            && part.classes.iter().all(has)
            && !part.not_classes.iter().any(has)
            // Last, as it takes the longest.
            && part.has.iter().all(|has| self.holds(id, sheet, has))
            && !part.not_has.iter().any(|has| self.holds(id, sheet, has))
    }

    /// Whether `class` stands for the element `id` is, or an attribute it
    /// has.
    fn is_named(&self, id: NodeId, class: Class) -> bool {
        match class.info().named {
            Some(Named::Tag(tag)) => self
                .nodes
                .get(id.0)
                .is_some_and(|node| node.tag == Some(tag)),
            Some(Named::InterestFor) => self.has_interest_for(id),
            None => false,
        }
    }

    /// Whether the nodes `id` is in are those a selector asks for.
    fn is_in(
        &self,
        id: NodeId,
        sheet: &'static Stylesheet,
        around: &'static [(Relation, Compound)],
    ) -> bool {
        let Some(((relation, part), rest)) = around.split_first()
        else {
            return true;
        };
        let mut at = self.parent(id);
        while let Some(outer) = at {
            let disabled = self.inherited[outer.slot()].disabled;
            let state = self.state(outer, disabled);
            if self.is(outer, state, sheet, part)
                && self.is_in(outer, sheet, rest)
            {
                return true;
            }
            if *relation == Relation::Child {
                return false;
            }
            at = self.parent(outer);
        }
        false
    }

    /// How the window `id` is in is seen, if `rule` asks about it.
    #[inline]
    pub(super) fn viewing(&self, id: NodeId, rule: &Rule) -> Viewing {
        let width = if rule.media == Media::ALL {
            0.0
        } else {
            self.width_around(id)
        };
        self.viewed(width)
    }

    /// How a window `width` wide is seen.
    fn viewed(&self, width: f64) -> Viewing {
        Viewing {
            width,
            reduced_motion: self.reduced_motion,
            color_scheme: self.color_scheme,
        }
    }

    /// The width of the window `id` is in.
    fn width_around(&self, id: NodeId) -> f64 {
        let mut root = id;
        while let Some(parent) = self.parent(root) {
            root = parent;
        }
        self.windows
            .iter()
            .find(|w| w.content == root)
            .map_or(0.0, |window| window.size.width)
    }

    // What to restyle.

    /// Marks what `id`'s `flags` changing may restyle.
    pub(super) fn states_changed(&self, id: NodeId, flags: Flags) {
        self.state_changed(id, state(flags));
    }

    pub(super) fn state_changed(&self, id: NodeId, state: State) {
        self.inside_changed(self.parent(id), Some(state));
        if let Some(declared) = &self.declared[id.slot()]
            && (declared.style.states().intersects(state)
                || (declared.component.is_some()
                    && self.part_depends_on(id, state)))
        {
            self.mark(id, Flags::STYLE);
        }
        for class in self.filed_under(id) {
            let info = class.info();
            if info.states.intersects(state) {
                self.mark(id, Flags::STYLE);
            }
            if info.inside_states.intersects(state) {
                self.restyle_inside(id, class);
            }
            if info.root_states.intersects(state) {
                self.root_state_changed(id, class, state);
            }
        }
    }

    /// Marks what `id` gaining or losing `[interestfor]` may restyle.
    pub(super) fn interest_for_changed(&self, id: NodeId) {
        self.mark(id, Flags::STYLE);
        self.mark_parts(id);
        for sheet in &self.named_sheets {
            if let Some(class) = sheet.filed_for(Named::InterestFor) {
                self.restyle_inside(id, class);
            }
        }
        self.inside_changed(self.parent(id), None);
    }

    /// Marks the nodes in `id` with a rule that asks for `class` around
    /// them.
    pub(super) fn restyle_inside(&self, id: NodeId, class: Class) {
        let inside = class.info().inside;
        if inside.is_empty() {
            return;
        }
        self.restyle_classed(id, |c| {
            c.sheet() == class.sheet() && inside.contains(&c.index())
        });
    }

    /// Marks `id` and the nodes in it that have a class `affected` picks,
    /// or are parts of what does.
    pub(super) fn restyle_classed(
        &self,
        id: NodeId,
        mut affected: impl FnMut(Class) -> bool,
    ) {
        for node in self.descendants(id) {
            let slot = node.slot();
            if self.filed_under(node).any(&mut affected)
                || self.part_at(slot).is_some_and(|(root, _)| {
                    self.filed_under(root).any(&mut affected)
                })
            {
                self.mark(node, Flags::STYLE);
            }
        }
    }

    /// Marks the nodes in `id`, which is there again, with rules for how
    /// they appear. For the style pass, which has yet to come to them:
    /// what `id` is in isn't told. Returns whether there are any.
    pub(super) fn restyle_appearing(&self, id: NodeId) -> bool {
        let Some(node) = self.nodes.get(id.0) else {
            return false;
        };
        // Stops marks from going on up.
        node.insert_flags(Flags::DIRTY_BELOW);
        let mut any = false;
        for child in self.children(id) {
            self.restyle_classed(child, |class| {
                let starts = !class.info().starting.is_empty();
                any |= starts;
                starts
            });
        }
        node.remove_flags(Flags::DIRTY_BELOW);
        any
    }

    /// Marks what `id` being in another node or window may restyle.
    pub(super) fn surroundings_changed(&self, id: NodeId) {
        self.restyle_classed(id, |class| {
            let info = class.info();
            info.nested || info.media || !info.starting.is_empty()
        });
    }

    /// Tells stylesheets whether the user asked for less motion, which
    /// `@media (prefers-reduced-motion)` asks about. They didn't, until
    /// this says so.
    ///
    /// Nothing else changes: what moves less, and how, is the
    /// stylesheets' to say.
    ///
    /// ```
    /// use scenery_ui::Ui;
    ///
    /// mod css {
    ///     scenery_ui::css!(
    ///         ".card { transition: opacity 150ms; }
    ///          @media (prefers-reduced-motion: reduce) {
    ///            .card { transition: none; }
    ///          }"
    ///     );
    /// }
    ///
    /// let mut ui = Ui::new();
    /// ui.set_reduced_motion(true);
    /// ```
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        if self.reduced_motion == reduced {
            return;
        }
        let before = self.viewed(0.0);
        self.reduced_motion = reduced;
        self.bars.refresh_all();
        self.preference_changed(before);
    }

    /// Whether the user asked for less motion, as
    /// [`set_reduced_motion`](Self::set_reduced_motion) was last told.
    #[must_use]
    pub fn reduced_motion(&self) -> bool {
        self.reduced_motion
    }

    /// Says which colours the user prefers, as
    /// `@media (prefers-color-scheme)` asks about: light ones, until this
    /// says otherwise.
    ///
    /// Nothing else changes: it is the stylesheets' to have other colours.
    ///
    /// ```
    /// use scenery_ui::Ui;
    /// use scenery_ui::style::ColorScheme;
    ///
    /// mod css {
    ///     scenery_ui::css!(
    ///         ".card { background: white; }
    ///          @media (prefers-color-scheme: dark) {
    ///            .card { background: black; }
    ///          }"
    ///     );
    /// }
    ///
    /// let mut ui = Ui::new();
    /// ui.set_color_scheme(ColorScheme::Dark);
    /// ```
    pub fn set_color_scheme(&mut self, scheme: ColorScheme) {
        if self.color_scheme != scheme {
            let before = self.viewed(0.0);
            self.color_scheme = scheme;
            self.preference_changed(before);
        }
    }

    /// Which colours the user prefers, as
    /// [`set_color_scheme`](Self::set_color_scheme) was last told.
    #[must_use]
    pub fn color_scheme(&self) -> ColorScheme {
        self.color_scheme
    }

    /// Marks what the user now preferring otherwise restyles, in every
    /// window: they were seen as `before`, whatever their widths.
    fn preference_changed(&self, before: Viewing) {
        // The `:root` rules.
        if self.sheets.iter().any(|sheet| sheet.root().media) {
            for root in self.roots() {
                self.mark(root, Flags::STYLE);
            }
        }
        for window in &self.windows {
            let width = window.size.width;
            self.viewing_changed(
                window.content,
                Viewing { width, ..before },
                self.viewed(width),
            );
        }
    }

    /// Marks what `window` going from one width to another restyles.
    pub(super) fn width_changed(
        &self,
        window: WindowId,
        before: f64,
        after: f64,
    ) {
        let root = self.content(window);
        self.viewing_changed(
            root,
            self.viewed(before),
            self.viewed(after),
        );
    }

    /// Marks what the window of `root` being seen otherwise restyles.
    fn viewing_changed(
        &self,
        root: NodeId,
        before: Viewing,
        after: Viewing,
    ) {
        if !self.uses_media || before == after {
            return;
        }
        self.restyle_classed(root, |class| {
            let rules = class.sheet().rules();
            let info = class.info();
            info.media
                && info.rules.iter().chain(info.parts).any(|&index| {
                    let media = rules[usize::from(index)].media;
                    media.matches(before) != media.matches(after)
                })
        });
    }

    /// `parent`'s first and last children, to see later
    /// [whether they changed](Self::ends_changed).
    pub(super) fn ends(&self, parent: NodeId) -> [Option<NodeId>; 2] {
        let Some(parent) = self.nodes.get(parent.0) else {
            return [None; 2];
        };
        let (first, last) = (parent.first_child, parent.last_child);
        let sibling = Node::is_sibling;
        [
            first_that(&self.nodes, sibling, first, |n| {
                n.next_sibling
            }),
            first_that(&self.nodes, sibling, last, |n| {
                n.prev_sibling
            }),
        ]
    }

    /// Marks what the children that were or became `parent`'s first and
    /// last being so restyles, if they aren't those in `before`.
    pub(super) fn ends_changed(
        &self,
        parent: NodeId,
        before: [Option<NodeId>; 2],
    ) {
        let after = self.ends(parent);
        let states = [State::FIRST_CHILD, State::LAST_CHILD];
        for ((before, after), state) in
            before.into_iter().zip(after).zip(states)
        {
            if before != after {
                for id in [before, after].into_iter().flatten() {
                    self.state_changed(id, state);
                }
            }
        }
    }
}
