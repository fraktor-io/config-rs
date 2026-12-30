// SPDX-License-Identifier: Apache-2.0

use alloc::{
  collections::{BTreeMap, BTreeSet},
  string::String,
  vec::Vec,
};

use crate::value::{ConfigObject, ConfigPath, ConfigValue};

/// What the evaluation of a merge stack has found so far. Only read with an environment.
pub(super) struct StackProgress {
  pub(super) field: Vec<String>,
  /// The layer that is being evaluated, and the ones below it. Empty while `lost` is.
  pub(super) remaining: Vec<ConfigValue>,
  /// The entries without a value that the objects above the current layer have lost.
  pub(super) lost: BTreeSet<Vec<String>>,
  /// Whether an object above the current layer has a value.
  pub(super) has_object_above: bool,
  /// Whether two objects of the stack have merged.
  pub(super) has_merged: bool,
  /// Whether an object of the stack stands above a value of another kind.
  pub(super) has_replaced: bool,
  /// The entries that were read while they were evaluated themselves.
  pub(super) cycled: Vec<ConfigPath>,
  /// How many references led to the stack.
  pub(super) followed: usize,
  /// The objects that references in the stack have read inside the field, as they are written and with their values.
  pub(super) read: BTreeMap<ConfigPath, (ConfigObject, ConfigObject)>,
}

impl StackProgress {
  pub(super) fn new(field: &[String], followed: usize) -> Self {
    Self {
      field: field.to_vec(),
      remaining: Vec::new(),
      lost: BTreeSet::new(),
      has_object_above: false,
      has_merged: false,
      has_replaced: false,
      cycled: Vec::new(),
      followed,
      read: BTreeMap::new(),
    }
  }

  pub(super) fn is_around(&self, path: &[String]) -> bool {
    path.len() > self.field.len() && path.starts_with(&self.field)
  }

  /// Notes the entries of `definition` that `resolved` lacks.
  pub(super) fn lose_entries(&mut self, definition: &ConfigObject, resolved: &ConfigObject) {
    let mut path = self.field.clone();
    collect_lost(definition, resolved, &mut path, &mut self.lost);
  }
}

fn collect_lost(
  definition: &ConfigObject,
  resolved: &ConfigObject,
  path: &mut Vec<String>,
  lost: &mut BTreeSet<Vec<String>>,
) {
  for (key, value) in definition.entries() {
    path.push(key.clone());
    match (value, resolved.get(key)) {
      | (_, None) => {
        let _ = lost.insert(path.clone());
      },
      | (ConfigValue::Object(inner), Some(ConfigValue::Object(resolved))) => collect_lost(inner, resolved, path, lost),
      | _ => {},
    }
    let _ = path.pop();
  }
}
