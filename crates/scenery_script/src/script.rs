//! [`Script`]: the state of one run of a script.
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use scenery_expr::{Expr, InputId, Value as Fixed};
use scenery_motiongfx::canvas::{CompiledScene, Scene};

use crate::animation::{Animatable, Axis};
use crate::function::Cx;
use crate::{
    Animation, Callback, Error, Function, Object, Value, Warning,
};

/// What a language does for the API during a call.
pub trait Language {
    /// Call `callback`, a function of the script, with `arguments`.
    ///
    /// # Errors
    ///
    /// The script's error, as [`Error::Language`].
    fn call(
        &self,
        callback: &Callback,
        arguments: Vec<Value>,
    ) -> Result<Value, Error>;

    /// Keep `warning` for the script's author, with the place of the call
    /// it is about, unless a call from there is [`fine`](Self::fine).
    fn warn(&self, warning: Warning);

    /// Never give `warning` about this place, as this call from it had a
    /// use. The same line can run again for something else.
    fn fine(&self, warning: Warning);
}

/// One run of a script: its scene, and what it can animate. Shared by the functions
/// a language registers.
#[derive(Debug, Default)]
pub struct Script(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    /// Every signal, and every property the script has read, by the
    /// input it is in expressions.
    animatable: HashMap<InputId, Animatable>,
    stage: Stage,
}

#[derive(Debug, Default)]
enum Stage {
    #[default]
    NoScene,
    Building(Box<Scene>),
    Compiled(Box<CompiledScene>),
    /// Compiling failed, or the scene was taken.
    Done,
}

impl Script {
    /// A script that hasn't run yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Call `function`. `language` is asked to call the script's own
    /// functions, during which it can call this again.
    ///
    /// # Errors
    ///
    /// Any misuse: the wrong arguments, or whatever the function refuses.
    pub fn call(
        &self,
        function: &Function,
        arguments: Vec<Value>,
        language: &dyn Language,
    ) -> Result<Value, Error> {
        let script = self;
        function.run(&Cx { script, language }, arguments)
    }

    /// The scene the script compiled, once it has run.
    ///
    /// # Errors
    ///
    /// [`Error::NotCompiled`] if it never called `compile`, or the scene
    /// was already taken.
    pub fn finish(&self) -> Result<CompiledScene, Error> {
        match std::mem::take(&mut self.state().stage) {
            Stage::Compiled(scene) => Ok(*scene),
            _ => Err(Error::NotCompiled),
        }
    }

    /// Held only while reading or changing the state, never while the
    /// script runs.
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().expect("the script's state isn't poisoned")
    }

    pub(crate) fn start_scene(&self) -> Result<(), Error> {
        let stage = &mut self.state().stage;
        if !matches!(stage, Stage::NoScene) {
            return Err(Error::SecondScene);
        }
        *stage = Stage::Building(Box::default());
        Ok(())
    }

    pub(crate) fn add(&self, object: &Object) -> Result<(), Error> {
        self.with_scene(|scene| object.add_to(scene))?
    }

    pub(crate) fn with_scene<T>(
        &self,
        change: impl FnOnce(&mut Scene) -> T,
    ) -> Result<T, Error> {
        match &mut self.state().stage {
            Stage::Building(scene) => Ok(change(scene)),
            _ => Err(Error::AlreadyCompiled),
        }
    }

    pub(crate) fn compile(
        &self,
        animations: Vec<Animation>,
    ) -> Result<(), Error> {
        let stage = &mut self.state().stage;
        if !matches!(stage, Stage::Building(_)) {
            return Err(Error::AlreadyCompiled);
        }
        if let Stage::Building(scene) =
            std::mem::replace(stage, Stage::Done)
        {
            let compiled = Animation::compile(*scene, animations)?;
            *stage = Stage::Compiled(Box::new(compiled));
        }
        Ok(())
    }

    pub(crate) fn signal(&self, initial: Fixed) -> Expr {
        self.keep(Animatable::signal(initial))
    }

    /// The property `name` of `object`, which must be in the scene.
    pub(crate) fn property(
        &self,
        object: &Object,
        name: &str,
    ) -> Result<Expr, Error> {
        let property =
            self.with_scene(|scene| object.property(name, scene))??;
        Ok(self.keep(property))
    }

    /// One part of the point `expr`, if it can be animated on its own.
    pub(crate) fn part(
        &self,
        expr: &Expr,
        axis: Axis,
    ) -> Result<Option<Expr>, Error> {
        let Some(animatable) = self.animatable(expr) else {
            return Ok(None);
        };
        let part =
            self.with_scene(|scene| animatable.part(axis, scene))?;
        Ok(part.map(|part| self.keep(part)))
    }

    /// Remember what animates `expr`, for [`Self::animatable`].
    fn keep(&self, (expr, animatable): (Expr, Animatable)) -> Expr {
        if let Some(input) = expr.as_input() {
            self.state().animatable.insert(input.id(), animatable);
        }
        expr
    }

    /// What animates `expr`, if it is a signal or a property and not a
    /// calculation.
    pub(crate) fn animatable(
        &self,
        expr: &Expr,
    ) -> Option<Animatable> {
        let id = expr.as_input()?.id();
        self.state().animatable.get(&id).cloned()
    }
}
