// SPDX-License-Identifier: Apache-2.0

//! The substitutions that one lookup follows, and what they gave.

use alloc::{
  collections::{BTreeMap, BTreeSet},
  string::String,
  vec::Vec,
};
use core::mem::{replace, take};

use fraktor_config_domain::resolve::CycleCut;

use super::Visit;
use crate::resolve::active_layer::ActiveLayer;

/// A substitution that a lookup follows, together with what is left of the path behind it. Another child of the same
/// target is another link and closes no cycle.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Link {
  pub(super) visit: Visit,
  pub(super) rest: Vec<String>,
}

impl Link {
  /// Whether what this link reads depends on how much of the merge stack of `layer` is left.
  fn overlaps(&self, layer: &ActiveLayer) -> bool {
    let target = self.visit.path.segments();
    let is_in_field = layer.field.len() <= target.len() + self.rest.len()
      && target.iter().chain(&self.rest).zip(&layer.field).all(|(key, field_key)| key == field_key);
    is_in_field || layer.field.starts_with(target)
  }
}

/// A link as one kind of reader asks for it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Question {
  pub(super) link: Link,
  pub(super) optional: bool,
  /// A probe leaves no marks, so the lookup itself does not know what only a probe has asked.
  pub(super) is_probe: bool,
  /// How often a resolved object had exposed omissions when the link was asked for. A variable may answer after that.
  pub(super) exposures: u64,
  /// Whether the lookup stands in a field that it has met again. An entry that it finds there belongs to the evaluation of
  /// that field, and does not lead back (`Resolver::visit_of_entry`).
  pub(super) is_reentered: bool,
}

/// The links of one lookup, and what they gave as an `Answer`.
///
/// Repeated layers lead to the same links. Without the known answers, each level of `a = ${?b}, a = ${?b}` would double
/// the steps of the lookup.
pub(super) struct Links<Answer> {
  /// The number of active layers at the start. The lookup has gone into the ones above.
  start: usize,
  /// The links that are being followed, the outermost first.
  followed: Vec<Link>,
  /// The links that were read since the innermost one of them was entered.
  reads: BTreeSet<Link>,
  /// How often a link led back to one that is being followed.
  cycles: usize,
  /// The lowest layer the lookup has gone into that overlaps with the link being followed, or with one behind it.
  overlap: CycleCut,
  known: BTreeMap<Question, Known<Answer>>,
}

/// An answer, and the links that were read to find it. It depends on no other layers than theirs.
struct Known<Answer> {
  answer: Answer,
  reads: BTreeSet<Link>,
}

/// What [`Links`] had recorded when a link was entered.
pub(super) struct EnteredLink {
  cycles: usize,
  overlap: CycleCut,
  reads: BTreeSet<Link>,
}

impl<Answer: Clone> Links<Answer> {
  pub(super) const fn new(start: usize) -> Self {
    Self {
      start,
      followed: Vec::new(),
      reads: BTreeSet::new(),
      cycles: 0,
      overlap: CycleCut::new(),
      known: BTreeMap::new(),
    }
  }

  pub(super) fn followed(&self) -> &[Link] {
    &self.followed
  }

  /// Whether `link` is being followed, so that it closes a cycle.
  pub(super) fn meets(&mut self, link: &Link) -> bool {
    let is_met = self.followed.contains(link);
    self.cycles += usize::from(is_met);
    is_met
  }

  /// The known answer to `question`. It does not hold inside the merge stack of a field that was read to find it.
  pub(super) fn answer(&mut self, question: &Question, layers: &[ActiveLayer]) -> Option<Answer> {
    let known = self.known.get(question)?;
    let is_apart = |layer: &ActiveLayer| !known.reads.iter().any(|link| link.overlaps(layer));
    if !layers[self.start..].iter().all(is_apart) {
      return None;
    }
    self.reads.extend(known.reads.iter().cloned());
    Some(known.answer.clone())
  }

  /// Records that `link` is read without being followed, while `layers` are active.
  pub(super) fn read(&mut self, link: Link, layers: &[ActiveLayer]) {
    self.mark_overlap(&link, layers);
    let _ = self.reads.insert(link);
  }

  fn mark_overlap(&mut self, link: &Link, layers: &[ActiveLayer]) {
    if let Some(place) = layers[self.start..].iter().position(|layer| link.overlaps(layer)) {
      self.overlap.cut(self.start + place);
    }
  }

  pub(super) fn enter(&mut self, link: Link, layers: &[ActiveLayer]) -> EnteredLink {
    let entered = EnteredLink {
      cycles: self.cycles,
      overlap: replace(&mut self.overlap, CycleCut::new()),
      reads: take(&mut self.reads),
    };
    self.mark_overlap(&link, layers);
    self.followed.push(link);
    entered
  }

  /// Ends the link that is being followed. Returns the links that were read for it, itself included, when it gives the
  /// same wherever this lookup meets it again: it has met no cycle, and has read no field that one of the `depth` active
  /// layers belongs to.
  pub(super) fn leave(&mut self, entered: EnteredLink, depth: usize) -> Option<BTreeSet<Link>> {
    self.reads.extend(self.followed.pop());
    let reads = replace(&mut self.reads, entered.reads);
    let is_apart = self.overlap.end_visit(depth);
    self.overlap = entered.overlap.join(self.overlap);
    if !is_apart || self.cycles != entered.cycles {
      self.reads.extend(reads);
      return None;
    }
    self.reads.extend(reads.iter().cloned());
    Some(reads)
  }

  /// Keeps the `answer` to `question`, and the links that [`Self::leave`] has returned for it.
  pub(super) fn know(&mut self, question: Question, answer: Answer, reads: BTreeSet<Link>) {
    let _ = self.known.insert(question, Known { answer, reads });
  }
}
