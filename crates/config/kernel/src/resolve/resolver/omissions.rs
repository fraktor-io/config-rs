// SPDX-License-Identifier: Apache-2.0

//! Fields without a value, and the variables of the environment that they no longer hide (#3527).

use alloc::{string::String, vec::Vec};
use core::mem::replace;

use fraktor_config_domain::{
  env::{EnvLookup, KnownOmission, OmissionMemory},
  merge::ValueKind,
};

use super::Resolver;
use crate::{
  resolve::{remembered::Remembered, resolved_slot::ResolvedSlot, stack_progress::StackProgress},
  value::{ConfigObject, ConfigPath, ConfigValue, Unresolved},
};

impl Resolver<'_> {
  /// The final value of the field at `path`, when it is known here.
  pub(super) fn recall(&mut self, path: &ConfigPath) -> Option<Remembered> {
    let known = self.memo.get(path)?.clone();
    if matches!(known.slot, ResolvedSlot::Omitted) {
      let omission = known.omission.reuse(
        self.gone.contains(path),
        self.shares_omissions(),
        self.exposures,
        self.visit_stack.len(),
      )?;
      self.private_omissions += u64::from(omission.is_private());
    }
    Some(known)
  }

  /// Keeps what the field at `path` gave for later readers. `is_final` tells it for an omission, and `private_before`
  /// is the number of [`Self::private_omissions`] before the field was evaluated.
  pub(super) fn remember(
    &mut self,
    path: &ConfigPath,
    slot: &ResolvedSlot,
    definition: &ConfigValue,
    is_final: bool,
    private_before: u64,
  ) {
    self.exposures += u64::from(matches!(slot, ResolvedSlot::Value(ConfigValue::Object(_))));
    let private_found = self.private_omissions - private_before;
    let omission = KnownOmission::found(self.shares_omissions(), private_found, self.exposures, self.visit_stack.len());
    if matches!(slot, ResolvedSlot::Omitted) {
      self.private_omissions += u64::from(omission.is_private());
    }
    if slot.is_memoized(is_final) {
      let _ = self.memo.insert(path.clone(), Remembered::new(slot.clone(), path, definition.clone(), omission));
    }
  }

  /// Without an environment, an omission is the same for every reader.
  pub(super) fn shares_omissions(&self) -> bool {
    self.env.is_none() || self.omissions.is_shared()
  }

  /// Runs `read` while omissions are shared as `omissions` says, and goes back to the current state after it.
  pub(super) fn with_omissions<T>(&mut self, omissions: OmissionMemory, read: impl FnOnce(&mut Self) -> T) -> T {
    let around = replace(&mut self.omissions, omissions);
    let result = read(self);
    self.omissions = around;
    result
  }

  /// Notes that the resolved object around each of `paths` lacks it.
  pub(super) fn lose(&mut self, paths: Vec<ConfigPath>) {
    let known = self.gone.len();
    self.gone.extend(paths.into_iter().filter(|path| EnvLookup::exposes_omission(path.len())));
    self.exposures += u64::from(self.gone.len() > known);
  }

  /// Whether a reference that stands here passes over the definition at `path`, which the object around it has lost.
  pub(super) fn reads_removed_child(&mut self, path: &ConfigPath) -> bool {
    if self.env.is_none() {
      return false;
    }
    let is_gone = self.is_gone(path) || self.is_lost_above(path);
    let passes_over = self.omissions.passes_over(is_gone, self.settled.get(path).copied());
    if self.omissions.is_shared() {
      if !self.settled.contains_key(path) {
        let _ = self.settled.insert(path.clone(), passes_over);
        if !passes_over {
          self.note_cycle(path);
        }
      } else if !self.is_evaluated_inside(path) {
        self.stacks.iter_mut().for_each(|stack| stack.cycled.retain(|cycled| cycled != path));
      }
    }
    passes_over
  }

  /// Whether a layer of `field` below the current one defines the entry at `path`. The layers from the first
  /// reference on need a lookup, because its value can hide the ones below it.
  fn is_defined_below(&mut self, field: &[String], path: &[String]) -> bool {
    let Some(current) = self.active_layers.iter().rev().find(|layer| layer.field == field) else {
      return false;
    };
    let mut from_reference = Vec::new();
    for (index, layer) in current.below.iter().enumerate() {
      match written_entry(layer, &path[field.len()..]) {
        | None => {},
        | Some(ConfigValue::Unresolved(_)) => {
          from_reference = current.below[index..].to_vec();
          break;
        },
        | Some(_) => return true,
      }
    }
    if from_reference.is_empty() || replace(&mut self.is_probing, true) {
      return false;
    }
    let is_defined = self.is_defined_in_layers(&from_reference, path, field.len());
    self.is_probing = false;
    is_defined
  }

  /// Forgets what the entries of `field` have given, because the object around them is evaluated again.
  pub(super) fn forget_entries(&mut self, field: &[String]) {
    let is_kept = |path: &ConfigPath| path.len() <= field.len() || !path.segments().starts_with(field);
    self.memo.retain(|path, _| is_kept(path));
    self.settled.retain(|path, _| is_kept(path));
    self.gone.retain(is_kept);
    let id_paths = &self.id_paths;
    self.whole_values.retain(|&id, _| !id_paths[id as usize].segments().starts_with(field));
  }

  /// Whether a field inside the one at `path` is being evaluated.
  fn is_evaluated_below(&self, path: &[String]) -> bool {
    let mut visits = self.visit_stack.as_slice().iter().filter_map(|&id| self.id_paths.get(id as usize));
    visits.any(|visit| visit.len() > path.len() && visit.segments().starts_with(path))
  }

  /// Begins the first of `layers` in the innermost merge stack.
  pub(super) fn enter_stack_layer(&mut self, layers: &[ConfigValue]) {
    if let Some(stack) = self.stacks.last_mut().filter(|stack| !stack.lost.is_empty()) {
      stack.remaining = layers.to_vec();
    }
  }

  /// Ends that layer, which is written as `definition` and has given `value`.
  pub(super) fn leave_stack_layer(&mut self, definition: &ConfigValue, value: &ConfigValue) {
    let Some(stack) = self.stacks.last_mut() else {
      return;
    };
    let ConfigValue::Object(resolved) = value else {
      stack.has_replaced = stack.has_object_above && value.is_resolved();
      return;
    };
    let is_empty = match definition {
      | ConfigValue::Object(object) => {
        stack.lose_entries(object, resolved);
        object.is_empty()
      },
      | _ => resolved.is_empty(),
    };
    stack.has_merged |= stack.has_object_above && !is_empty;
    stack.has_object_above = true;
  }

  /// Keeps `resolved` for the lower layers of the merge stack around `path`, when a reference in that stack has read
  /// the object that is `written` there.
  pub(super) fn know_entry(&mut self, path: &ConfigPath, written: &ConfigObject, resolved: &ConfigObject) {
    let followed = self.followed.len();
    let is_around = |stack: &&mut StackProgress| stack.followed < followed && stack.is_around(path.segments());
    if let Some(stack) = self.stacks.iter_mut().rev().find(is_around) {
      let _ = stack.read.insert(path.clone(), (written.clone(), resolved.clone()));
    }
  }

  /// What a reference in the merge stack around `path` has read there, when it is `written` in the current layer.
  pub(super) fn known_entry(&mut self, path: &ConfigPath, written: &ConfigObject) -> Option<ConfigObject> {
    let has_read = |stack: &&StackProgress| stack.is_around(path.segments()) && stack.read.contains_key(path);
    let stack = self.stacks.iter().rev().find(has_read)?;
    let (known, resolved) = stack.read.get(path)?;
    if known != written || self.replacing.contains(&stack.field) {
      return None;
    }
    let _ = self.unsure_objects.insert(stack.field.clone());
    Some(resolved.clone())
  }

  /// Whether a higher layer of a merge stack around `path` has lost it, and no layer from the current one on has it.
  fn is_lost_above(&mut self, path: &ConfigPath) -> bool {
    let segments = path.segments();
    let stack = self.stacks.iter().rev().find(|stack| stack.lost.contains(segments));
    let Some((depth, layers)) = stack.map(|stack| (stack.field.len(), stack.remaining.clone())) else {
      return false;
    };
    if replace(&mut self.is_probing, true) {
      return false;
    }
    let is_missing = self.is_missing_in_layers(&layers, segments, depth);
    self.is_probing = false;
    is_missing
  }

  /// Notes that the entry at `path` is read while it is evaluated itself, in the only object of its merge stack so far.
  fn note_cycle(&mut self, path: &ConfigPath) {
    if !self.followed.is_empty() || !self.is_evaluated_inside(path) {
      return;
    }
    if let Some(stack) = self.stacks.iter_mut().rev().find(|stack| stack.is_around(path.segments())) {
      stack.cycled.push(path.clone());
    }
  }

  /// Ends the innermost merge stack. A cycle settles an entry for the readers after it only when objects have merged. Tells
  /// whether an object of the stack has replaced a value of another kind.
  pub(super) fn leave_stack(&mut self) -> bool {
    let Some(stack) = self.stacks.pop() else {
      return false;
    };
    if !stack.has_merged {
      for path in stack.cycled {
        let _ = self.settled.remove(&path);
      }
    }
    stack.has_replaced
  }

  /// Whether the resolved object around `path` lacks it. Only told with an environment.
  pub(super) fn is_gone(&self, path: &ConfigPath) -> bool {
    self.env.is_some() && (self.gone.contains(path) || self.is_missing_in_resolved_parent(path))
  }

  /// Whether a field around `path` has its final value, and that value has nothing at `path`.
  fn is_missing_in_resolved_parent(&self, path: &ConfigPath) -> bool {
    let segments = path.segments();
    (1..segments.len()).any(|depth| {
      let resolved = ConfigPath::from_segments(segments[..depth].to_vec()).ok().and_then(|field| self.memo.get(&field));
      let Some(ResolvedSlot::Value(value)) = resolved.map(|known| &known.slot) else {
        return false;
      };
      let found = segments[depth..].iter().try_fold(value, |value, key| match value {
        | ConfigValue::Object(object) => object.get(key),
        | _ => None,
      });
      found.is_none()
    })
  }

  /// Whether the final value of the field at `path` is known and is no object.
  pub(super) fn is_known_as_non_object(&self, path: &ConfigPath) -> bool {
    let known = self.memo.get(path).map(|known| &known.slot);
    matches!(known, Some(ResolvedSlot::Value(value)) if !matches!(value, ConfigValue::Object(_) | ConfigValue::Unresolved(_)))
  }

  /// Whether no reference is being followed that stands in the object at `field`, or outside of it.
  fn follows_nothing_inside(&self, field: &[String]) -> bool {
    let stack = self.stacks.iter().rev().find(|stack| stack.field == field);
    self.followed.len() == stack.map_or(0, |stack| stack.followed)
  }

  /// Whether an object around `path` has replaced a value of another kind. Only told with an environment.
  pub(super) fn is_in_replacing_object(&mut self, path: &[String]) -> bool {
    if self.env.is_none() {
      return false;
    }
    let mut object = self.root;
    let mut has_replaced = false;
    for (index, key) in path.iter().enumerate() {
      has_replaced |= object.value_kind() == ValueKind::ClosedObject;
      match object.get(key) {
        | Some(ConfigValue::Object(child)) => object = child,
        | Some(ConfigValue::Unresolved(Unresolved::DelayedMerge(..))) if index + 1 < path.len() => {
          let field = &path[..=index];
          if !has_replaced && !self.replacing.contains(field) {
            if self.follows_nothing_inside(field) && !self.is_evaluated_below(path) {
              let _ = self.unsure_objects.insert(field.to_vec());
            }
            return false;
          }
          return has_replaced || !self.is_defined_below(field, path);
        },
        | value => return has_replaced && value.is_some(),
      }
    }
    has_replaced
  }
}

/// What `layer` has at `rest`, or the reference on the way there.
pub(super) fn written_entry<'v>(layer: &'v ConfigValue, rest: &[String]) -> Option<&'v ConfigValue> {
  let mut value = layer;
  for key in rest {
    match value {
      | ConfigValue::Object(object) => value = object.get(key)?,
      | ConfigValue::Unresolved(_) => return Some(value),
      | _ => return None,
    }
  }
  Some(value)
}
