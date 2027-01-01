// SPDX-License-Identifier: Apache-2.0

//! Substitution lookups through object paths and merge layers, with environment fallback.

use alloc::{boxed::Box, string::String, vec, vec::Vec};
use core::mem::replace;

use fraktor_config_domain::{
  env::EnvLookup,
  merge::ValueKind,
  resolve::{
    cycle::{BackReference, CopiedEntry, CopiedReading, WholeReading},
    AroundLayer, CopyForm, CycleCut, CycleVerdict, LookupPlace, LookupStep, PathWalk, ResolveVerdict, StackExhaustion,
  },
};

use super::{
  links::{Link, Links, Question},
  omissions::written_entry,
  unresolved_error,
  whole_value::WholeValue,
  Reference, Resolver, Visit,
};
use crate::{
  config_error::ConfigError,
  resolve::{
    active_layer::ActiveLayer,
    env_fallback::{env_list, env_value},
  },
  value::{ConcatPart, ConfigPath, ConfigValue, Unresolved},
};

/// The links of one lookup. A reference that goes on from the root has no answer at the place of its `include`.
pub(super) type LookupLinks = Links<Option<ExtractOutcome>>;

/// What a reference finds.
pub(super) enum Lookup {
  /// A value of the tree, which may hold references itself.
  Tree(ConfigValue),
  Environment(ConfigValue),
  Missing,
  /// Nothing stands at the place of the `include` statement, so the path from the root is next.
  NotAtInclude,
  /// See [`ExtractOutcome::Unresolvable`].
  Unresolvable,
  /// See [`ExtractOutcome::ClosesCycle`].
  ClosesCycle,
  /// See [`ExtractOutcome::LeadsBack`]. `entry` is there when the path leads to the field itself, and not to an object
  /// around it.
  LeadsBack {
    place: usize,
    entry: Option<OtherLayers>,
  },
}

/// Whether another layer in the merge stack (above or below the layer that leads back) defines the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OtherLayers {
  HaveNothing,
  HaveValue,
}

/// An [`ExtractOutcome::Found`] that a lookup holds back.
#[derive(Debug, Clone)]
pub(super) struct HeldValue {
  value: Box<ConfigValue>,
  exhausted: Vec<StackExhaustion>,
  others: OtherLayers,
}

#[derive(Debug, Clone)]
pub(super) enum ExtractOutcome {
  /// A value, and the merge stacks around it that have nothing left to add to it.
  Found(ConfigValue, Vec<StackExhaustion>),
  MissingInObject,
  HiddenByNonObject,
  /// An object that has replaced a value lacks the entry, and hides what stands below it.
  HiddenByObject,
  /// A required substitution on the way has no value, and unresolved substitutions are allowed.
  Unresolvable,
  /// The path leads through a concatenation that is being resolved, and nothing below it has a value.
  ClosesCycle,
  /// The path leads through a reference to the field at this place of the visit stack, or to an object around it. That
  /// field is being resolved, and the reference with that path closes the cycle, not the one on the way. For the field
  /// itself, it has the value that was found there. A merge goes on with it that has to resolve a higher layer first.
  LeadsBack(usize, Option<HeldValue>),
}

impl Resolver<'_> {
  /// The layers of the entry `field` in what stands below the layer at `place`. A failure shows once that layer is
  /// evaluated itself.
  pub(super) fn entry_below(&mut self, place: usize, field: &[String]) -> Vec<ConfigValue> {
    let layer = &self.active_layers[place];
    let (depth, below) = (layer.field.len(), layer.below.clone());
    let is_probing = replace(&mut self.is_probing, true);
    let outcome = self.probe_layers(&below, field, depth);
    self.is_probing = is_probing;
    match outcome {
      | Some(ExtractOutcome::Found(ConfigValue::Unresolved(Unresolved::DelayedMerge(layers, _)), _)) => layers,
      | Some(ExtractOutcome::Found(only, _)) => vec![only],
      | _ => Vec::new(),
    }
  }

  /// What `layers`, which stand at the first `depth` segments of `path`, have there. A failure shows once they are
  /// evaluated themselves, and so does a cycle.
  fn probe_layers(&mut self, layers: &[ConfigValue], path: &[String], depth: usize) -> Option<ExtractOutcome> {
    let (has_failed, required_cycle) = (self.has_failed, self.required_cycle.take());
    let cuts = (self.cycle_cut, self.walk_cut, self.cut_links);
    let links = &mut LookupLinks::new(self.active_layers.len());
    let outcome = self.in_walk(|resolver| resolver.extract_from_layers(layers, path, depth, links));
    self.has_failed = has_failed;
    self.required_cycle = required_cycle;
    (self.cycle_cut, self.walk_cut, self.cut_links) = cuts;
    outcome.ok()
  }

  /// Whether `layers` are objects without an entry at `path`. They stand at its first `depth` segments.
  pub(super) fn is_missing_in_layers(&mut self, layers: &[ConfigValue], path: &[String], depth: usize) -> bool {
    matches!(self.probe_layers(layers, path, depth), Some(ExtractOutcome::MissingInObject))
  }

  /// Whether one of `layers` defines the entry at `path`. They stand at its first `depth` segments.
  pub(super) fn is_defined_in_layers(&mut self, layers: &[ConfigValue], path: &[String], depth: usize) -> bool {
    matches!(self.probe_layers(layers, path, depth), Some(ExtractOutcome::Found(value, _)) if !value.may_be_omitted())
  }

  /// Asks a single `layers[index]` for `path` (whose first `depth` segments match the stack) while preserving
  /// failure and cycle-cut state.
  fn probe_layer(
    &mut self,
    layers: &[ConfigValue],
    index: usize,
    path: &[String],
    depth: usize,
    links: &mut LookupLinks,
  ) -> Result<ExtractOutcome, ConfigError> {
    let (has_failed, required_cycle) = (self.has_failed, self.required_cycle.take());
    let cuts = (self.cycle_cut, self.walk_cut, self.cut_links);
    let asks_for_entry = replace(&mut self.asks_for_entry, true);
    let outcome = self.in_walk(|resolver| {
      resolver
        .in_layer(&path[..depth], layers, index, |resolver| resolver.extract_path(&layers[index], path, depth, links))
    });
    self.asks_for_entry = asks_for_entry;
    self.has_failed = has_failed;
    self.required_cycle = required_cycle;
    (self.cycle_cut, self.walk_cut, self.cut_links) = cuts;
    outcome
  }

  /// Whether `layers`, which stand at the first `depth` segments of `path`, define an entry at `path` before any
  /// non-object layer hides it.
  fn has_entry_in_layers(
    &mut self,
    layers: &[ConfigValue],
    path: &[String],
    depth: usize,
    links: &mut LookupLinks,
  ) -> bool {
    let rest = &path[depth..];
    for (index, layer) in layers.iter().enumerate() {
      match entry_probe(layer, rest) {
        | EntryProbe::Defined | EntryProbe::DefinedLast => return true,
        | EntryProbe::HiddenByNonObject | EntryProbe::HiddenByObject => return false,
        | EntryProbe::Absent => {},
        | EntryProbe::UnresolvedPrefix => match self.probe_layer(layers, index, path, depth, links) {
          | Ok(ExtractOutcome::Found(..)) => return true,
          | Ok(ExtractOutcome::LeadsBack(_, Some(held))) if held.others == OtherLayers::HaveValue => return true,
          | Ok(ExtractOutcome::HiddenByNonObject | ExtractOutcome::HiddenByObject) => return false,
          | Err(ConfigError::ExpansionExceeded { .. }) => return false,
          | Ok(_) | Err(_) => {},
        },
      }
    }
    false
  }

  /// Whether the first merge stack that `path` leads through in `value`, which stands at the first `depth` segments of it,
  /// has the entry above a value that is no object.
  pub(super) fn has_hidden_below_entry(&mut self, value: &ConfigValue, path: &[String], depth: usize) -> bool {
    let mut value = value;
    for (index, key) in path.iter().enumerate().skip(depth) {
      match value {
        | ConfigValue::Object(object) => match object.get(key) {
          | Some(child) => value = child,
          | None => return false,
        },
        | ConfigValue::Unresolved(Unresolved::DelayedMerge(layers, _)) => {
          return self.is_hidden_below_entry(layers, path, index);
        },
        | _ => return false,
      }
    }
    false
  }

  /// Whether `layers`, which stand at the first `depth` segments of `path`, have an entry at `path` above a value that
  /// is no object there.
  fn is_hidden_below_entry(&mut self, layers: &[ConfigValue], path: &[String], depth: usize) -> bool {
    let mut has_entry = false;
    for (index, layer) in layers.iter().enumerate() {
      if self.has_hidden_below_entry(layer, path, depth) {
        return true;
      }
      match entry_probe(layer, &path[depth..]) {
        | EntryProbe::Defined => has_entry = true,
        | EntryProbe::Absent => {},
        | EntryProbe::HiddenByNonObject => return has_entry,
        | EntryProbe::DefinedLast | EntryProbe::HiddenByObject => return false,
        | EntryProbe::UnresolvedPrefix => {
          match self.probe_layer(layers, index, path, depth, &mut LookupLinks::new(self.active_layers.len())) {
            | Ok(ExtractOutcome::Found(value, _)) if hides_lower_layers(&value) => return false,
            | Ok(ExtractOutcome::Found(..)) => has_entry = true,
            | Ok(ExtractOutcome::HiddenByNonObject) => return has_entry,
            | Ok(ExtractOutcome::HiddenByObject) => return false,
            | Ok(_) | Err(_) => {},
          }
        },
      }
    }
    false
  }

  /// What a reference reads that looks back from the layer at `place`: the lower layers of the field, and below
  /// them what the lower layers of the objects around it have there.
  pub(super) fn layers_below(
    &mut self,
    place: usize,
    links: &mut LookupLinks,
  ) -> Result<Vec<ConfigValue>, ConfigError> {
    let field = self.active_layers[place].field.clone();
    let mut layers = self.active_layers[place].below.clone();
    let scope = self.active_layers[place].scope;
    let walk = self.walks.last().copied().filter(|walk| walk.owns(place));
    for outer in (0..place).rev() {
      let around = &self.active_layers[outer];
      if around.field == field && walk.is_some_and(|walk| !walk.owns(outer)) {
        continue;
      }
      match scope.around(outer, field.starts_with(&around.field), around.looks_back, !layers.is_empty()) {
        | AroundLayer::Skipped => continue,
        | AroundLayer::Ends => break,
        | AroundLayer::Adds => {},
      }
      let (depth, below) = (around.field.len(), around.below.clone());
      let outcome = self.in_walk(|resolver| resolver.extract_from_layers(&below, &field, depth, links))?;
      if let ExtractOutcome::Found(value, _) = outcome {
        layers.push(value);
      }
    }
    Ok(layers)
  }

  /// Looks `reference` up in the tree at its current place, and after the last place in the environment. Every value at
  /// its path ends the lookup, `null` as well (`HOCON.md:614-622,1008-1049,1534-1554`).
  pub(super) fn lookup(&mut self, reference: Reference<'_>, links: &mut LookupLinks) -> Result<Lookup, ConfigError> {
    let path = reference.target();
    let back = self.visibility(path.segments(), self.chain.start()).looks_back_from();
    let tree_value = match self.lookup_raw(path, links)? {
      | ExtractOutcome::Found(ConfigValue::Object(object), _) => Some(ConfigValue::Object(object.after_lookup())),
      | ExtractOutcome::Found(value, _) => Some(value),
      | ExtractOutcome::MissingInObject | ExtractOutcome::HiddenByNonObject | ExtractOutcome::HiddenByObject => None,
      | ExtractOutcome::Unresolvable => return Ok(Lookup::Unresolvable),
      | ExtractOutcome::ClosesCycle
        if reference.place() == LookupPlace::IncludeSite && self.active_reference_around(path.segments()).is_none() =>
      {
        return Ok(Lookup::NotAtInclude)
      },
      | ExtractOutcome::ClosesCycle => return Ok(Lookup::ClosesCycle),
      | ExtractOutcome::LeadsBack(place, below) => {
        return Ok(Lookup::LeadsBack { place, entry: below.map(|held| held.others) })
      },
    };
    let evaluated = back.and_then(|place| self.visit_of_layer(place));
    self.cycle_cut.look_back(evaluated, tree_value.is_some());
    let closes_cycle = self.active_reference_around(path.segments()).is_some()
      || back.is_some_and(|place| self.is_reached_by_look_back(place));
    let from_env = match reference.place().after(tree_value.is_some(), closes_cycle) {
      | LookupStep::Root => return Ok(Lookup::NotAtInclude),
      | LookupStep::Missing => return Ok(Lookup::Missing),
      | LookupStep::Environment => self.read_env(reference, back)?,
      | LookupStep::Value => None,
    };
    let verdict =
      ResolveVerdict::decide(reference.optional, tree_value.is_some(), self.env.is_some(), from_env.is_some());
    Ok(match verdict {
      | ResolveVerdict::UseTreeValue => tree_value.map_or(Lookup::Missing, Lookup::Tree),
      | ResolveVerdict::UseEnvFallback => from_env.map_or(Lookup::Missing, Lookup::Environment),
      | ResolveVerdict::OmitOptional | ResolveVerdict::ErrorUnresolved => Lookup::Missing,
    })
  }

  /// Looks up the raw value. Only a self-reference in this substitution chain reads below an active layer.
  fn lookup_raw(&mut self, target: &ConfigPath, links: &mut LookupLinks) -> Result<ExtractOutcome, ConfigError> {
    let path = target.segments();
    let visibility = self.visibility(path, self.chain.start());
    if self.reads_removed_child(target) && visibility.reads_final_value() {
      return Ok(ExtractOutcome::MissingInObject);
    }
    if let Some(place) = visibility.looks_back_from() {
      if self.only_definitions.iter().any(|(field, depth)| field == target && place < *depth) {
        return Ok(ExtractOutcome::MissingInObject);
      }
      if self.walks.first().is_some_and(|walk| walk.owns(place)) {
        self.walk_cut.cut(place);
      }
      let depth = self.active_layers[place].field.len();
      let below = self.layers_below(place, links)?;
      if !below.is_empty() {
        self.reserve_layer()?;
      }
      return self.in_walk(|resolver| resolver.extract_from_layers(&below, path, depth, links));
    }
    let Some(entry) = path.first().and_then(|first| self.root.get(first)).cloned() else {
      return Ok(ExtractOutcome::MissingInObject);
    };
    match self.in_walk(|resolver| resolver.extract_path(&entry, path, 1, links))? {
      | ExtractOutcome::Found(ConfigValue::Unresolved(Unresolved::Copied { field, value, reading }), exhausted) => {
        self.enter_copy_again(field, value, reading, exhausted, links)
      },
      | outcome => Ok(outcome),
    }
  }

  /// A lookup that leads back to the field that is being evaluated reads the layers below the current one.
  fn enter_copy_again(
    &mut self,
    field: ConfigPath,
    value: Box<ConfigValue>,
    reading: CopiedReading,
    exhausted: Vec<StackExhaustion>,
    links: &mut LookupLinks,
  ) -> Result<ExtractOutcome, ConfigError> {
    let visit = Visit { path: field.clone(), layers_left: None };
    links.read(Link { visit, rest: Vec::new() }, &self.active_layers);
    let place = self.visibility(field.segments(), self.chain.start()).looks_back_from();
    let Some(place) = place.filter(|&place| self.active_layers[place].field == field.segments()) else {
      return Ok(ExtractOutcome::Found(
        ConfigValue::Unresolved(Unresolved::Copied { field, value, reading }),
        exhausted,
      ));
    };
    let below = self.layers_below(place, links)?;
    if below.is_empty() {
      return Ok(ExtractOutcome::MissingInObject);
    }
    let value = Box::new(ConfigValue::Unresolved(Unresolved::DelayedMerge(below, value.origin().clone())));
    Ok(ExtractOutcome::Found(ConfigValue::Unresolved(Unresolved::Copied { field, value, reading }), exhausted))
  }

  /// Runs `read` as a walk of its own.
  fn in_walk<T>(&mut self, read: impl FnOnce(&mut Self) -> T) -> T {
    let depth = self.active_layers.len();
    self.walks.push(PathWalk::new(depth));
    let result = self.in_scope(self.scope.walk(depth), read);
    let _ = self.walks.pop();
    result
  }

  /// Runs `read` after the current walk has gone on into a child.
  fn in_child<T>(&mut self, read: impl FnOnce(&mut Self) -> T) -> T {
    let depth = self.active_layers.len();
    let Some(walk) = self.walks.last_mut() else {
      return read(self);
    };
    let around = replace(walk, walk.enter_child(depth));
    let result = read(self);
    if let Some(walk) = self.walks.last_mut() {
      *walk = around;
    }
    result
  }

  /// Whether the field of the layer at `place` was itself entered by a look back that had one layer left. With several
  /// layers left, the last one of them has nothing to look back to, and that is no cycle.
  pub(super) fn is_reached_by_look_back(&self, place: usize) -> bool {
    let layer = &self.active_layers[place];
    self.active_layers[..place].iter().any(|above| above.field == layer.field)
      && (layer.stack_height == 1 || self.is_beside_reentered(&layer.field))
  }

  /// Whether a reference in `field` led back to an object around it that has another entry being evaluated.
  fn is_beside_reentered(&self, field: &[String]) -> bool {
    let path = |id: &u32| self.id_paths[*id as usize].segments();
    let visits = self.visit_stack.as_slice();
    let Some(reader) = visits.last().map(path).filter(|reader| *reader != field) else {
      return false;
    };
    let is_around = |object: &[String], entry: &[String]| object.len() < entry.len() && entry.starts_with(object);
    let mut later = visits.iter().map(path).skip_while(|visit| *visit != field);
    later.any(|visit| is_around(visit, field) && is_around(visit, reader))
  }

  /// The place on the visit stack of the field of the layer at `place`.
  fn visit_of_layer(&self, place: usize) -> Option<usize> {
    let field = &self.active_layers[place].field;
    self.visit_stack.as_slice().iter().position(|&id| self.id_paths[id as usize].segments() == field)
  }

  /// Reads the environment for `reference`, which looks back from the layer at `back`.
  ///
  /// Nothing is read when the reference closes a cycle: the field that it looks back in was itself entered by a look
  /// back or has no other definition, or a field around its path is a reference that is still being evaluated.
  pub(super) fn read_env(
    &mut self,
    reference: Reference<'_>,
    back: Option<usize>,
  ) -> Result<Option<ConfigValue>, ConfigError> {
    let Some(env) = self.env else {
      return Ok(None);
    };
    let path = reference.target();
    let closes_cycle = back.map(|place| {
      let layer = &self.active_layers[place];
      EnvLookup::closes_cycle(self.is_reached_by_look_back(place), layer.is_only_append, layer.field == path.segments())
    });
    let literal_dot = path.segments().iter().any(|key| key.contains('.'));
    let lookup = EnvLookup::for_path(path.len(), literal_dot, reference.list_suffix);
    match lookup.in_chain(closes_cycle, self.active_reference_around(path.segments())) {
      | EnvLookup::Blocked => Ok(None),
      | EnvLookup::Cut(field) => {
        self.cycle_cut.cut(field);
        Ok(None)
      },
      | EnvLookup::Name => env_value(env, path),
      | EnvLookup::List => env_list(env, path.last(), || self.consume_budget(0, 1)),
    }
  }

  /// The place on the visit stack of a field around `path` that is a reference.
  fn active_reference_around(&self, path: &[String]) -> Option<usize> {
    self.visit_stack.as_slice().iter().position(|&id| {
      let field = self.id_paths[id as usize].segments();
      EnvLookup::encloses(field.len(), path.len(), path.starts_with(field), self.is_reference(field))
    })
  }

  /// Whether the document has nothing but a reference at `field`.
  fn is_reference(&self, field: &[String]) -> bool {
    let mut layers: Vec<&ConfigValue> = field.first().and_then(|key| self.root.get(key)).into_iter().collect();
    for key in &field[1..] {
      layers = layers.into_iter().flat_map(ConfigValue::merge_layers).filter_map(|layer| layer.entry(key)).collect();
    }
    matches!(layers[..], [ConfigValue::Unresolved(unresolved)] if !matches!(unresolved, Unresolved::DelayedMerge(..)))
  }

  /// Follows `path` in `value`, which stands at the first `depth` segments of it.
  fn extract_path(
    &mut self,
    value: &ConfigValue,
    path: &[String],
    depth: usize,
    links: &mut LookupLinks,
  ) -> Result<ExtractOutcome, ConfigError> {
    self.consume_budget(0, 1)?;
    let Some(key) = path.get(depth) else {
      return Ok(ExtractOutcome::Found(value.clone(), Vec::new()));
    };
    match value {
      | ConfigValue::Object(obj) => match obj.get(key) {
        | Some(child) => self.in_child(|resolver| resolver.extract_path(child, path, depth + 1, links)),
        | None => {
          if obj.value_kind() == ValueKind::ClosedObject {
            Ok(ExtractOutcome::HiddenByObject)
          } else {
            Ok(ExtractOutcome::MissingInObject)
          }
        },
      },
      | ConfigValue::Unresolved(Unresolved::DelayedMerge(layers, _)) => {
        self.extract_from_layers(layers, path, depth, links)
      },
      | ConfigValue::Unresolved(Unresolved::Concatenation(parts, _)) => {
        let whole = self.whole_value(&path[..depth], &path[depth..], value)?;
        if parts.iter().any(|p| !matches!(p.value(), ConfigValue::Object(_) | ConfigValue::Unresolved(_))) {
          return Ok(ExtractOutcome::HiddenByNonObject);
        }
        match whole {
          | WholeValue::Has(whole) => return self.extract_path(&whole, path, depth, links),
          | WholeValue::HasNone => return Ok(ExtractOutcome::MissingInObject),
          | WholeValue::IsActive => return Ok(ExtractOutcome::ClosesCycle),
          | WholeValue::StaysOpen => {},
        }
        self.merge_extracted(
          None,
          parts.iter().rev().map(ConcatPart::value),
          links,
          |_| Vec::new(),
          |_, _, _| false,
          |resolver, _, part, links| resolver.extract_path(part, path, depth, links),
        )
      },
      | ConfigValue::Unresolved(Unresolved::Substitution {
        path: target,
        include_keys,
        optional,
        list_suffix,
        origin,
      }) => {
        let reference = Reference {
          path: target,
          include_keys: *include_keys,
          from_root: None,
          optional: *optional,
          list_suffix: *list_suffix,
          origin,
        };
        match self.follow_substitution(reference, &path[depth..], links)? {
          | ExtractOutcome::ClosesCycle => {
            let field = ConfigPath::from_segments(path[..depth].to_vec())?;
            let end = BackReference::behind(*optional, self.is_active_value(&field));
            if end == BackReference::HandsOn {
              return Ok(ExtractOutcome::ClosesCycle);
            }
            self.end_back_reference(end, reference, None).map(|_| ExtractOutcome::MissingInObject)
          },
          | outcome => Ok(outcome),
        }
      },
      | ConfigValue::Unresolved(Unresolved::Copied { field, value, .. }) => {
        let path = [field.segments(), &path[depth..]].concat();
        let layers = value.merge_layers();
        match self.in_walk(|resolver| resolver.extract_from_layers(layers, &path, field.len(), links))? {
          | ExtractOutcome::Found(value, exhausted) => {
            Ok(ExtractOutcome::Found(value.copied_from(&mut path.clone())?, exhausted))
          },
          | ExtractOutcome::LeadsBack(place, Some(held)) => {
            let value = Box::new(held.value.copied_from(&mut path.clone())?);
            Ok(ExtractOutcome::LeadsBack(place, Some(HeldValue { value, ..held })))
          },
          | outcome => Ok(outcome),
        }
      },
      | _ => Ok(ExtractOutcome::HiddenByNonObject),
    }
  }

  /// Follows `path` in the merge stack of its first `depth` segments. A layer that refers to its own field reads the
  /// layers below it.
  fn extract_from_layers(
    &mut self,
    layers: &[ConfigValue],
    path: &[String],
    depth: usize,
    links: &mut LookupLinks,
  ) -> Result<ExtractOutcome, ConfigError> {
    if depth == path.len() {
      return Ok(match layers {
        | [] => ExtractOutcome::MissingInObject,
        // A layer with a reference stays a stack, so that nothing stands below it once it is evaluated.
        | [only] if only.is_resolved() => ExtractOutcome::Found(only.clone(), Vec::new()),
        | [top, ..] => ExtractOutcome::Found(
          ConfigValue::Unresolved(Unresolved::DelayedMerge(layers.to_vec(), top.origin().clone())),
          Vec::new(),
        ),
      });
    }
    let is_active_list_below_object = |index: usize| {
      matches!(layers[index], ConfigValue::List(..))
        && layers[..index].iter().any(|above| matches!(above, ConfigValue::Object(_)))
        && self.is_active_layer(&path[..depth], layers.len() - index)
    };
    let end =
      (0..layers.len()).find(|&index| is_active_list_below_object(index)).map_or(layers.len(), |index| index + 1);
    let lower_entries = |index: usize| written_entries(&layers[index + 1..], &path[depth..]).collect();
    let has_lower_entry = |resolver: &mut Self, index: usize, links: &mut LookupLinks| {
      resolver.has_entry_in_layers(&layers[index + 1..], path, depth, links)
    };
    self.merge_extracted(
      Some(self.active_layers.len()),
      layers[..end].iter(),
      links,
      lower_entries,
      has_lower_entry,
      |resolver, index, layer, links| {
        resolver.in_layer(&path[..depth], layers, index, |resolver| resolver.extract_path(layer, path, depth, links))
      },
    )
  }

  /// Merges what `extract` finds in each layer, the winning one first, until a layer hides the rest or the rest is read
  /// already. `stack` is the place of the current layer, and a concatenation has none. `lower_entries` has what is written
  /// below the layer at an index.
  fn merge_extracted<'v>(
    &mut self,
    stack: Option<usize>,
    layers: impl Iterator<Item = &'v ConfigValue>,
    links: &mut LookupLinks,
    lower_entries: impl Fn(usize) -> Vec<&'v ConfigValue>,
    has_lower_entry: impl Fn(&mut Self, usize, &mut LookupLinks) -> bool,
    mut extract: impl FnMut(&mut Self, usize, &ConfigValue, &mut LookupLinks) -> Result<ExtractOutcome, ConfigError>,
  ) -> Result<ExtractOutcome, ConfigError> {
    let mut found: Option<ConfigValue> = None;
    let mut read_to_end = Vec::new();
    let mut reading = WholeReading::new();
    let mut layers = layers.enumerate();
    while let Some((index, layer)) = layers.next() {
      let is_whole = stack.is_some() && matches!(layer, ConfigValue::Unresolved(Unresolved::Concatenation(..)));
      if !reading.reads(is_whole) {
        if self.ends_stack(layer, |resolver| extract(resolver, index, layer, links))? {
          break;
        }
        continue;
      }
      let outcome = match extract(self, index, layer, links)? {
        | ExtractOutcome::LeadsBack(_, Some(held))
          if lower_entries(index).into_iter().any(is_concatenation)
            || found.as_ref().is_some_and(|top| top.value_kind() == ValueKind::Unresolved) =>
        {
          ExtractOutcome::Found(*held.value, held.exhausted)
        },
        | outcome => outcome,
      };
      match outcome {
        | ExtractOutcome::ClosesCycle => {
          reading = reading.meet_start(is_whole);
          if !reading.has_value() {
            found = None;
            read_to_end.clear();
          }
        },
        | ExtractOutcome::Found(..) | ExtractOutcome::MissingInObject | ExtractOutcome::Unresolvable
          if reading.is_complete() => {},
        | ExtractOutcome::Found(val, exhausted) => {
          let (own, outer): (Vec<_>, Vec<_>) = exhausted.into_iter().partition(|mark| mark.ends(stack));
          read_to_end.extend(outer);
          let merged = found.as_ref().map_or_else(|| val.clone(), |top| top.with_fallback(&val));
          if !own.is_empty() || matches!(layer, ConfigValue::Object(o) if o.value_kind() == ValueKind::ClosedObject) {
            return Ok(ExtractOutcome::Found(merged, read_to_end));
          }
          reading = reading.find(!matches!(merged.value_kind(), ValueKind::Object | ValueKind::Unresolved));
          found = Some(merged);
        },
        | ExtractOutcome::MissingInObject => {},
        | hidden @ (ExtractOutcome::HiddenByNonObject | ExtractOutcome::HiddenByObject) => {
          if matches!(layer, ConfigValue::List(..)) {
            for (index, layer) in layers.filter(|(_, layer)| !is_waiting_list(layer)) {
              if self.ends_stack(layer, |resolver| extract(resolver, index, layer, links))? {
                break;
              }
            }
          }
          return Ok(match found {
            | Some(ConfigValue::Object(top)) => {
              ExtractOutcome::Found(ConfigValue::Object(top.hidden_from_lookup()), read_to_end)
            },
            | Some(top) => ExtractOutcome::Found(top, read_to_end),
            | None => hidden,
          });
        },
        | ExtractOutcome::Unresolvable => return Ok(ExtractOutcome::Unresolvable),
        | ExtractOutcome::LeadsBack(place, None) => return Ok(ExtractOutcome::LeadsBack(place, None)),
        | ExtractOutcome::LeadsBack(place, Some(held)) => {
          let has_value =
            held.others == OtherLayers::HaveValue || found.is_some() || has_lower_entry(self, index, links);
          let held = HeldValue {
            value: match found {
              | Some(top) => Box::new(top.with_fallback(&held.value)),
              | None => held.value,
            },
            others: if has_value { OtherLayers::HaveValue } else { OtherLayers::HaveNothing },
            ..held
          };
          return Ok(ExtractOutcome::LeadsBack(place, Some(held)));
        },
      }
    }
    if reading.closes_cycle() {
      return Ok(ExtractOutcome::ClosesCycle);
    }
    Ok(found.map_or(ExtractOutcome::MissingInObject, |value| ExtractOutcome::Found(value, read_to_end)))
  }

  /// Whether `layer`, which stands below the value that a path has found, hides the layers below it. A path that leads
  /// through a merge stack resolves the references in all of its layers, so a failure of `extract` counts here as well.
  fn ends_stack(
    &mut self,
    layer: &ConfigValue,
    extract: impl FnOnce(&mut Self) -> Result<ExtractOutcome, ConfigError>,
  ) -> Result<bool, ConfigError> {
    if layer.is_resolved() && hides_lower_layers(layer) {
      return Ok(true);
    }
    Ok(matches!(extract(self)?, ExtractOutcome::HiddenByNonObject | ExtractOutcome::HiddenByObject))
  }

  /// Follows `rest` in the value that the substitution `reference` stands for, at one place after the other.
  fn follow_substitution(
    &mut self,
    reference: Reference<'_>,
    rest: &[String],
    links: &mut LookupLinks,
  ) -> Result<ExtractOutcome, ConfigError> {
    let target = reference.target();
    match self.extract_from_substitution(reference, rest, links) {
      | Ok(Some(outcome)) => Ok(outcome),
      | Ok(None) => {
        let path = reference.path_from_root()?;
        self.follow_substitution(Reference { from_root: Some(&path), ..reference }, rest, links)
      },
      | Err(ConfigError::Cycle { chain })
        if !self.has_failed && decide_cycle(reference.optional, target, &chain) == CycleVerdict::OmitLink =>
      {
        self.required_cycle = None;
        Ok(ExtractOutcome::MissingInObject)
      },
      | Err(err) => Err(err),
    }
  }

  /// Follows `rest` at the current place of `reference`. Returns nothing when the path from the root is next.
  fn extract_from_substitution(
    &mut self,
    reference: Reference<'_>,
    rest: &[String],
    links: &mut LookupLinks,
  ) -> Result<Option<ExtractOutcome>, ConfigError> {
    let sub_path = reference.target();
    let visibility = self.visibility(sub_path.segments(), self.chain.start());
    let layers_left = self.layers_left(visibility.looks_back_from());
    let looks_back = layers_left.is_some();
    let link = Link { visit: Visit { path: sub_path.clone(), layers_left }, rest: rest.to_vec() };
    if links.meets(&link) {
      if reference.optional {
        self.cut_links += 1;
        return Ok(Some(ExtractOutcome::MissingInObject));
      }
      return Err(ConfigError::Cycle { chain: build_seen_cycle_chain(links.followed(), &link) });
    }
    let is_plain = !reference.list_suffix && reference.place() == LookupPlace::Root;
    let question = Question {
      link: link.clone(),
      optional: reference.optional,
      is_probe: self.asks_for_entry,
      exposures: self.exposures,
      is_reentered: self.has_reentered_layer(),
    };
    let known = if is_plain { links.answer(&question, &self.active_layers) } else { None };
    let (outcome, holds_everywhere) = match known {
      | Some(outcome) => (outcome, true),
      | None => {
        if links.followed().len() >= self.options.max_depth() {
          return Err(ConfigError::ExpansionExceeded { limit: self.options.max_depth() as u64 });
        }
        let entered = links.enter(link, &self.active_layers);
        let around = replace(&mut self.walk_cut, CycleCut::new());
        let outcome = self.extract_below_substitution(reference, rest, links);
        let depth = self.active_layers.len();
        let holds_everywhere = self.walk_cut.end_visit(depth);
        self.walk_cut = around.join(self.walk_cut);
        let reads = links.leave(entered, depth).filter(|_| is_plain && holds_everywhere);
        let outcome = outcome?;
        if let Some(reads) = reads.filter(|_| !outcome.as_ref().is_some_and(marks_stack)) {
          links.know(question, outcome.clone(), reads);
        }
        (outcome, holds_everywhere)
      },
    };
    let (place, value, exhausted, others) = match outcome {
      | Some(ExtractOutcome::Found(value, exhausted)) => {
        let entry = [sub_path.segments(), rest].concat();
        let leads_on = !rest.is_empty() && visibility.active_layer_inside().is_none() && !is_concatenation(&value);
        let place = self.visit_of_entry(&entry).filter(|_| leads_on);
        (place, value, exhausted, OtherLayers::HaveNothing)
      },
      | Some(ExtractOutcome::LeadsBack(place, Some(held))) => (Some(place), *held.value, held.exhausted, held.others),
      | outcome => return Ok(outcome),
    };
    let copy = self.hand_on(value, exhausted, reference, rest, looks_back, holds_everywhere)?;
    Ok(Some(match (place, copy) {
      | (Some(place), ExtractOutcome::Found(value, exhausted)) => {
        ExtractOutcome::LeadsBack(place, Some(HeldValue { value: Box::new(value), exhausted, others }))
      },
      | (_, copy) => copy,
    }))
  }

  /// What the reader of `reference` gets for `value`, which a lookup has found at `rest` in the target.
  fn hand_on(
    &self,
    value: ConfigValue,
    exhausted: Vec<StackExhaustion>,
    reference: Reference<'_>,
    rest: &[String],
    looks_back: bool,
    holds_everywhere: bool,
  ) -> Result<ExtractOutcome, ConfigError> {
    let mut path = [reference.target().segments(), rest].concat();
    if self.keeps_entry_field(&value, &path, !rest.is_empty(), looks_back)? {
      let field = ConfigPath::from_segments(path)?;
      let value = Box::new(value);
      let copy = ConfigValue::Unresolved(Unresolved::Copied { field, value, reading: CopiedReading::Entry });
      return Ok(ExtractOutcome::Found(copy, exhausted));
    }
    let named = value.named_field(&path);
    let copy = match CopyForm::decide(value.is_free_of(&path), named, holds_everywhere) {
      | CopyForm::AsFound => value,
      | CopyForm::Reference => {
        if let Some(place) = self.visit_around(&path) {
          return Ok(ExtractOutcome::LeadsBack(place, None));
        }
        let is_whole = self.is_whole_value(&path, &exhausted);
        let reference = self.reference_to(path, reference.optional, &value)?;
        if is_whole {
          reference.set_apart()
        } else {
          reference
        }
      },
      | CopyForm::InItsField => value.copied_from(&mut path)?,
    };
    Ok(ExtractOutcome::Found(copy, exhausted))
  }

  /// The place on the visit stack of the entry at `path`, when a reference to it reads its final value.
  ///
  /// There is none when a concatenation needs the entry as a part of its value, or when the walk has met a field again
  /// that is being evaluated. The entry then belongs to that evaluation.
  fn visit_of_entry(&self, path: &[String]) -> Option<usize> {
    if !self.visibility(path, self.chain.start()).reads_final_value() {
      return None;
    }
    let is_part_of_whole = |layer: &ActiveLayer| {
      path.starts_with(&layer.field) && written_entries(&layer.below, &path[layer.field.len()..]).any(is_concatenation)
    };
    if self.active_layers.iter().any(is_part_of_whole) {
      return None;
    }
    if self.has_reentered_layer() {
      return None;
    }
    self.visit_stack.as_slice().iter().position(|&id| self.id_paths[id as usize].segments() == path)
  }

  /// Whether the outermost lookup has met a field again that is being evaluated.
  fn has_reentered_layer(&self) -> bool {
    let is_walked = |place: usize| self.walks.first().is_none_or(|walk| walk.owns(place));
    let (walked, evaluated): (Vec<_>, Vec<_>) =
      self.active_layers.iter().enumerate().partition(|&(place, _)| is_walked(place));
    walked.iter().any(|(_, layer)| evaluated.iter().any(|(_, own)| own.looks_back && own.field == layer.field))
  }

  /// Whether `value`, which a lookup found for the field at `path`, is handed on with that field.
  fn keeps_entry_field(
    &self,
    value: &ConfigValue,
    path: &[String],
    is_inside: bool,
    looks_back: bool,
  ) -> Result<bool, ConfigError> {
    let is_reference = matches!(value, ConfigValue::Unresolved(Unresolved::Substitution { .. }));
    let visit = Visit { path: ConfigPath::from_segments(path.to_vec())?, layers_left: None };
    let is_visited = self.visit_ids.get(&visit).is_some_and(|&id| self.visit_stack.contains(id));
    Ok(CopiedEntry::keeps_its_field(is_reference, is_inside, looks_back, is_visited))
  }

  /// Only an optional link in the document can cut a cycle. A visit with fewer layers left can still
  /// resolve to an absent definition (`HOCON.md:630-642,714-717,849-853`).
  fn reference_to(
    &self,
    path: Vec<String>,
    link_is_optional: bool,
    value: &ConfigValue,
  ) -> Result<ConfigValue, ConfigError> {
    let visibility = self.visibility(&path, self.chain.start());
    let narrowed = visibility.looks_back_from().or(visibility.active_layer_inside());
    let visit = Visit { path: ConfigPath::from_segments(path)?, layers_left: self.layers_left(narrowed) };
    let active = self.visit_ids.get(&visit).is_some_and(|&id| self.visit_stack.contains(id));
    let optional = CopyForm::needs_optional_reference(link_is_optional, !active && value.may_be_omitted());
    Ok(ConfigValue::Unresolved(Unresolved::Substitution {
      path: visit.path,
      include_keys: 0,
      optional,
      list_suffix: false,
      origin: value.origin().derived(),
    }))
  }

  /// Whether what the outermost lookup found for the field at `path` has nothing below it. `exhausted` has the merge
  /// stacks that were read to their end on the way.
  fn is_whole_value(&self, path: &[String], exhausted: &[StackExhaustion]) -> bool {
    let Some(walk) = self.walks.first() else {
      return false;
    };
    exhausted.iter().any(|mark| {
      let layer = self.active_layers.get(mark.place());
      layer.is_some_and(|layer| mark.completes(*walk, path.starts_with(&layer.field)))
    })
  }

  fn extract_below_substitution(
    &mut self,
    reference: Reference<'_>,
    rest: &[String],
    links: &mut LookupLinks,
  ) -> Result<Option<ExtractOutcome>, ConfigError> {
    match self.lookup(reference, links)? {
      | Lookup::NotAtInclude => Ok(None),
      | Lookup::Unresolvable => Ok(Some(ExtractOutcome::Unresolvable)),
      | Lookup::ClosesCycle => Ok(Some(ExtractOutcome::ClosesCycle)),
      | Lookup::LeadsBack { place, entry: None } => Ok(Some(ExtractOutcome::LeadsBack(place, None))),
      // The path goes on with `rest`, so it is this reference that leads back to the entry and has no value.
      | Lookup::Missing | Lookup::LeadsBack { .. } if reference.optional => Ok(Some(ExtractOutcome::MissingInObject)),
      | Lookup::Missing | Lookup::LeadsBack { .. } if self.options.allow_unresolved() => {
        Ok(Some(ExtractOutcome::Unresolvable))
      },
      | Lookup::Missing | Lookup::LeadsBack { .. } => Err(unresolved_error(reference)),
      // What this lookup has read to its end is another path than the one that goes on with `rest`.
      | Lookup::Tree(raw_sub) | Lookup::Environment(raw_sub) => {
        let sub_path = reference.target();
        let path = [sub_path.segments(), rest].concat();
        if !rest.is_empty()
          && self.visibility(&path, self.chain.start()).reads_final_value()
          && self.is_gone(&ConfigPath::from_segments(path.clone())?)
        {
          let is_hidden = self.is_known_as_non_object(sub_path);
          return Ok(Some(if is_hidden { ExtractOutcome::HiddenByNonObject } else { ExtractOutcome::MissingInObject }));
        }
        let entry = self.visibility(&path, self.chain.start()).looks_back_from();
        if let Some(place) = entry.filter(|&place| !rest.is_empty() && self.active_layers[place].field == path) {
          let below = self.layers_below(place, links)?;
          return self.extract_from_layers(&below, &path, path.len(), links).map(Some);
        }
        let found = self.extract_path(&raw_sub, &path, sub_path.len(), links)?;
        let place = self.visibility(sub_path.segments(), self.chain.start()).looks_back_from();
        let own = place.filter(|&place| !rest.is_empty() && self.active_layers[place].field == sub_path.segments());
        Ok(Some(match (found, own) {
          // `a = ${a}` has read all layers below the current one.
          | (ExtractOutcome::Found(value, mut exhausted), Some(place)) => {
            exhausted.push(StackExhaustion::below(place));
            ExtractOutcome::Found(value, exhausted)
          },
          | (ExtractOutcome::LeadsBack(back_place, Some(_)), _)
            if !rest.is_empty()
              && self
                .visit_stack
                .as_slice()
                .get(back_place)
                .is_some_and(|&id| self.id_paths[id as usize] == *sub_path) =>
          {
            if reference.optional {
              ExtractOutcome::MissingInObject
            } else if self.options.allow_unresolved() {
              ExtractOutcome::Unresolvable
            } else {
              return Err(unresolved_error(reference));
            }
          },
          | (other, _) => other,
        }))
      },
    }
  }
}

/// What `layers` have at `path`, or on the way there.
fn written_entries<'v>(layers: &'v [ConfigValue], path: &'v [String]) -> impl Iterator<Item = &'v ConfigValue> {
  layers.iter().filter_map(|layer| written_entry(layer, path))
}

/// Whether `outcome` names a merge stack by its place among the active layers.
fn marks_stack(outcome: &ExtractOutcome) -> bool {
  match outcome {
    | ExtractOutcome::Found(_, exhausted) | ExtractOutcome::LeadsBack(_, Some(HeldValue { exhausted, .. })) => {
      !exhausted.is_empty()
    },
    | _ => false,
  }
}

enum EntryProbe {
  Defined,
  /// The layer has the entry, and hides what the layers below it have there.
  DefinedLast,
  Absent,
  HiddenByNonObject,
  HiddenByObject,
  UnresolvedPrefix,
}

fn entry_probe(layer: &ConfigValue, rest: &[String]) -> EntryProbe {
  let mut value = layer;
  let mut is_last = false;
  for key in rest {
    is_last |= hides_lower_layers(value);
    match value {
      | ConfigValue::Object(object) => match object.get(key) {
        | Some(child) => value = child,
        | None => return if is_last { EntryProbe::HiddenByObject } else { EntryProbe::Absent },
      },
      | ConfigValue::Unresolved(_) => return EntryProbe::UnresolvedPrefix,
      | _ => return EntryProbe::HiddenByNonObject,
    }
  }
  if is_last || (hides_lower_layers(value) && !is_waiting_list(value)) {
    EntryProbe::DefinedLast
  } else {
    EntryProbe::Defined
  }
}

/// Whether a merge ends with `value`, so that no layer below it counts.
fn hides_lower_layers(value: &ConfigValue) -> bool {
  !matches!(value.value_kind(), ValueKind::Object | ValueKind::Unresolved)
}

/// Whether `value` is a list with a reference.
fn is_waiting_list(value: &ConfigValue) -> bool {
  matches!(value, ConfigValue::List(..)) && !value.is_resolved()
}

/// Whether `entry` has a value only as a whole.
const fn is_concatenation(entry: &ConfigValue) -> bool {
  matches!(entry, ConfigValue::Unresolved(Unresolved::Concatenation(..)))
}

fn build_seen_cycle_chain(seen: &[Link], repeated: &Link) -> Vec<String> {
  let start = seen.iter().position(|link| link == repeated).unwrap_or(0);
  seen[start..].iter().chain([repeated]).map(|link| link.visit.path.render()).collect()
}

/// Asks the domain what a cycle below the link to `path` means. Every entry of `chain` is numbered
/// by the first entry with the same text, and a path that is not in `chain` gets a number of its own.
fn decide_cycle(optional: bool, path: &ConfigPath, chain: &[String]) -> CycleVerdict {
  let number_of = |text: &str| chain.iter().position(|entry| entry == text).unwrap_or(chain.len());
  let numbered: Vec<usize> = chain.iter().map(|entry| number_of(entry)).collect();
  CycleVerdict::decide(optional, number_of(&path.render()), &numbered)
}
