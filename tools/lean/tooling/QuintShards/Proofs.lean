-- SPDX-License-Identifier: Apache-2.0
import QuintShards.Funs

/-!
The shard counts, the gate, and the shard that the next item goes to.

`lightest_spec` puts every item into a shard that exists, and `split_is_complete` adds up such a split: no item is
lost, and none is counted twice.
-/
namespace QuintShards.Proofs

open Aeneas Aeneas.Std Result quint_shards_domain

/-! ## Shard counts -/

def size : shard_count.ShardCount → Nat
  | .One => 1
  | .Two => 2
  | .Four => 4
  | .Eight => 8
  | .Sixteen => 16

/-- Either `n` is the size of a count and `of` returns it, or `n` is no size and `of` returns nothing. -/
theorem of_cases (n : U64) :
    (∃ count, n.val = size count ∧ shard_count.ShardCount.of n = ok (some count)) ∨
      ((∀ count, n.val ≠ size count) ∧ shard_count.ShardCount.of n = ok none) := by
  unfold shard_count.ShardCount.of
  split
  · exact .inl ⟨.One, rfl, rfl⟩
  · exact .inl ⟨.Two, rfl, rfl⟩
  · exact .inl ⟨.Four, rfl, rfl⟩
  · exact .inl ⟨.Eight, rfl, rfl⟩
  · exact .inl ⟨.Sixteen, rfl, rfl⟩
  · rename_i one two four eight sixteen
    refine .inr ⟨fun count same => ?_, rfl⟩
    cases count
    · exact one (UScalar.eq_of_val_eq same)
    · exact two (UScalar.eq_of_val_eq same)
    · exact four (UScalar.eq_of_val_eq same)
    · exact eight (UScalar.eq_of_val_eq same)
    · exact sixteen (UScalar.eq_of_val_eq same)

theorem size_injective (a b : shard_count.ShardCount) (same : size a = size b) : a = b := by
  cases a <;> cases b <;> simp_all [size]

theorem is_size_iff (n : Nat) : (∃ count, n = size count) ↔ n ∈ [1, 2, 4, 8, 16] := by
  constructor
  · rintro ⟨count, rfl⟩
    cases count <;> simp [size]
  · intro h
    simp only [List.mem_cons, List.not_mem_nil, or_false] at h
    rcases h with rfl | rfl | rfl | rfl | rfl
    · exact ⟨.One, rfl⟩
    · exact ⟨.Two, rfl⟩
    · exact ⟨.Four, rfl⟩
    · exact ⟨.Eight, rfl⟩
    · exact ⟨.Sixteen, rfl⟩

/-- `of` accepts 1, 2, 4, 8, and 16, and nothing else. -/
theorem of_accepts_iff (n : U64) :
    (∃ count, shard_count.ShardCount.of n = ok (some count)) ↔ n.val ∈ [1, 2, 4, 8, 16] := by
  rw [← is_size_iff]
  rcases of_cases n with ⟨own, value, reads⟩ | ⟨other, reads⟩
  · exact ⟨fun _ => ⟨own, value⟩, fun _ => ⟨own, reads⟩⟩
  · constructor
    · rintro ⟨count, same⟩
      rw [reads] at same
      simp at same
    · rintro ⟨count, same⟩
      exact absurd same (other count)

theorem number_spec (count : shard_count.ShardCount) :
    shard_count.ShardCount.number count ⦃ n => n.val = size count ⦄ := by
  cases count <;> simp [shard_count.ShardCount.number, size]

/-- `of` reads back what `number` writes. -/
theorem number_round_trip (count : shard_count.ShardCount) :
    (do let n ← shard_count.ShardCount.number count
        shard_count.ShardCount.of n) = ok (some count) := by
  have reads_back : ∀ n : U64, n.val = size count → shard_count.ShardCount.of n = ok (some count) := by
    intro n same
    rcases of_cases n with ⟨own, value, reads⟩ | ⟨other, _⟩
    · rw [reads, size_injective own count (value.symm.trans same)]
    · exact absurd same (other count)
  cases count <;> simp only [shard_count.ShardCount.number, bind_ok] <;> exact reads_back _ rfl

/-! ## The gate -/

/-- The gate passes exactly when the count is allowed, the matrix matches it, and every shard succeeded. -/
theorem gate_accepts_iff (n : U64) (matrix succeeded : Bool) :
    shard_count.gate_accepts n matrix succeeded ⦃ passes =>
      (passes = true ↔ n.val ∈ [1, 2, 4, 8, 16] ∧ matrix = true ∧ succeeded = true) ⦄ := by
  unfold shard_count.gate_accepts
  rw [← is_size_iff]
  rcases of_cases n with ⟨own, value, reads⟩ | ⟨other, reads⟩
  · have allowed : ∃ count, n.val = size count := ⟨own, value⟩
    cases matrix <;> cases succeeded <;> simp [reads, allowed]
  · have refused : ¬ ∃ count, n.val = size count := fun ⟨count, same⟩ => other count same
    simp only [reads, bind_ok, WP.spec_ok, refused, false_and, iff_false]
    simp

/-! ## The shard of the next item -/

/-- `best` is the first of the least among the first `n` loads. -/
def Least (loads : List U64) (best n : Nat) : Prop :=
  best < n ∧ (∀ j, j < n → (loads[best]!).val ≤ (loads[j]!).val) ∧
    ∀ j, j < best → (loads[best]!).val < (loads[j]!).val

theorem lightest_loop_spec (loads : Slice U64) :
    ∀ (k : Nat) (best i : Usize), i.val + k = loads.val.length → Least loads.val best.val i.val →
      lpt.lightest_loop loads best i ⦃ r => Least loads.val r.val loads.val.length ⦄ := by
  intro k
  induction k with
  | zero =>
    intro best i hi h
    rw [lpt.lightest_loop]
    have hnot : ¬ (i < Slice.len loads) := by scalar_tac
    have hn : i.val = loads.val.length := by scalar_tac
    simp only [hnot, ↓reduceIte, WP.spec_ok]
    rw [← hn]
    exact h
  | succ k ih =>
    intro best i hi h
    obtain ⟨hb, hmin, hfirst⟩ := h
    rw [lpt.lightest_loop]
    have hlt : i < Slice.len loads := by scalar_tac
    have hi_nat : i.val < loads.val.length := by omega
    have hb_nat : best.val < loads.val.length := by omega
    have hidx : Slice.index_usize loads i = ok (loads.val[i.val]'hi_nat) := by
      simp [Slice.index_usize, hi_nat]
    have hbest : Slice.index_usize loads best = ok (loads.val[best.val]'hb_nat) := by
      simp [Slice.index_usize, hb_nat]
    have ei : loads.val[i.val]! = loads.val[i.val]'hi_nat := getElem!_pos loads.val i.val hi_nat
    have eb : loads.val[best.val]! = loads.val[best.val]'hb_nat := getElem!_pos loads.val best.val hb_nat
    simp only [hlt, ↓reduceIte, hidx, hbest, bind_ok]
    by_cases hless : loads.val[i.val]'hi_nat < loads.val[best.val]'hb_nat
    · have hless' : (loads.val[i.val]!).val < (loads.val[best.val]!).val := by
        rw [ei, eb]
        scalar_tac
      simp only [hless, ↓reduceIte, bind_ok]
      step as ⟨ i1, hi1 ⟩
      have hi1' : i1.val = i.val + 1 := by scalar_tac
      refine ih i i1 (by omega) ⟨by omega, fun j hj => ?_, fun j hj => ?_⟩
      · by_cases e : j = i.val
        · subst e
          exact Nat.le_refl _
        · have := hmin j (by omega)
          omega
      · have := hmin j hj
        omega
    · have hless' : (loads.val[best.val]!).val ≤ (loads.val[i.val]!).val := by
        rw [ei, eb]
        scalar_tac
      simp only [hless, ↓reduceIte, bind_ok]
      step as ⟨ i1, hi1 ⟩
      have hi1' : i1.val = i.val + 1 := by scalar_tac
      refine ih best i1 (by omega) ⟨by omega, fun j hj => ?_, hfirst⟩
      by_cases e : j = i.val
      · subst e
        exact hless'
      · exact hmin j (by omega)

/-- With at least one shard, the next item goes to a shard that exists: the first one with the least load. -/
theorem lightest_spec (loads : Slice U64) (some_shard : 0 < loads.val.length) :
    lpt.lightest loads ⦃ r => Least loads.val r.val loads.val.length ⦄ := by
  unfold lpt.lightest
  have h0 : (0#usize).val = 0 := by simp
  have h1 : (1#usize).val = 1 := by simp
  refine lightest_loop_spec loads (loads.val.length - 1) 0#usize 1#usize (by omega)
    ⟨by omega, fun j hj => ?_, fun j hj => ?_⟩
  · have e : j = (0#usize).val := by omega
    subst e
    exact Nat.le_refl _
  · omega

/-! ## The whole split

A split is the list of the shard of each item, with the shards numbered from 0. -/

theorem count_with_one_more (shard : Nat) (split : List Nat) (k : Nat) :
    ((List.range k).map ((shard :: split).count ·)).sum =
      ((List.range k).map (split.count ·)).sum + if shard < k then 1 else 0 := by
  induction k with
  | zero => simp
  | succ k ih =>
    simp only [List.range_succ, List.map_append, List.sum_append, List.map_cons, List.map_nil, List.sum_cons,
      List.sum_nil]
    rw [ih, List.count_cons]
    simp only [beq_iff_eq]
    split <;> split <;> split <;> omega

/-- When every item is in one of the `k` shards, the shards together hold each item exactly once. -/
theorem split_is_complete (split : List Nat) (k : Nat) (in_range : ∀ shard ∈ split, shard < k) :
    ((List.range k).map (split.count ·)).sum = split.length := by
  induction split with
  | nil => induction k <;> simp_all [List.range_succ]
  | cons shard split ih =>
    have here : shard < k := in_range shard (by simp)
    rw [count_with_one_more, ih fun other mem => in_range other (by simp [mem])]
    simp [here]

end QuintShards.Proofs
