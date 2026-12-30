// SPDX-License-Identifier: Apache-2.0
// spec-kind: interface
// spec-version: 0.2.0
//
// What a reference reads that finds an entry without a value in the merge stack of an object, and how a reference ends
// that closes a cycle.
//
// Pekko hands its configuration to config v1.4.9. The rules are therefore those of its `HOCON.md` (#3). Its
// `config/src/main` was not read. Where `HOCON.md` leaves the order of evaluation open, the published jar was observed
// as a black box, and it gives the same values for every document of this spec.
//
// Pekko: no counterpart.
module config_layered_omission_contract {
  // fraktor-added: the document of the first state, before any was resolved.
  pure val FIRST: Document = { text: Lost(Apart), env: true }

  // fraktor-added: what surrounds `g.c = ${?g.d}, g.d = ${?unset}`, whose `g.d` comes to nothing. The two entries stand
  // in layers of their own (`Apart`) or in one object. Or a lower layer has `g.d` as well, or a field before `g` reads it.
  // With `ReadByReference`, a higher layer has a reference to the object of the reader.
  type Around = Apart | InOneObject | DefinedBelow | ReadBefore | ReadByReference

  // fraktor-added: what the object of `g.c = ${?g.c}` meets in the merge stack of `g`, before `h` reads `g.c`.
  // `ReadBeside` is another entry of the same object that reads `g.c` first.
  type Meets = NoObject | EmptyBelow | EmptyAbove | EntryBelow | EntryAbove | ReadBeside

  // fraktor-added: what stands below the object of `g.c = ${?g.c}`. `Referenced` is a number that a reference has, and
  // `UnderReference` a number below a reference without a value.
  type Below = Unset | Referenced | UnderReference | ReferencedObject

  // fraktor-added: which field of the cycle `${?reference} z` and `${target}` is resolved first: the one that the required
  // reference names, the one that has it, or a field outside of the cycle that reads the target.
  type Entered = AtTheTarget | AtTheReference | Outside

  // fraktor-added: what the merge stack of `g.c` has next to `g.c = ${?m}`, whose `m = ${g.c}` leads back to it. Lower
  // layers have no value (`BelowNothing`) or refer to `g.c`, and so do higher ones. With `ThroughTheObject`, the lowest
  // layer is `g.c = ${g.c}`, and `m` is the entry `g.d = ${?g}`.
  type Stack = Alone | AboveNothing | AboveOneReference | AboveTwoReferences | BelowNothing | BelowAReference
    | ThroughTheObject

  // fraktor-added: what `b` has below `b = ${?a}`, which leads `a.x = ${?b.x}` back to itself. With `Concatenated`, the
  // reference to `a` is an operand of a concatenation.
  type Behind = NoValue | LowerValue | Concatenated

  // fraktor-added: one text, named by the entry that its reader asks for.
  type Text = Lost(Around) | Cycled(Meets) | Replaced(Below) | Required(Entered) | LooksBack(Stack) | LeadsBack(Behind)

  // fraktor-added: the text, and whether the environment has a variable for each entry.
  type Document = { text: Text, env: bool }

  // fraktor-added: what the reader ends with. `Written` is a value of the document.
  type Reading = Unread | Variable | Missing | Written | Fails

  // fraktor-added: the document that was resolved last, and what its reader has.
  type State = { document: Document, reading: Reading }

  // fraktor-added: the step that a replay plays.
  type Action = Begin | Resolve(Document)

  // fraktor-added: the one state variable.
  var state: State

  // fraktor-added: names the step for the replay.
  var lastAction: Action

  // fraktor-added: every merge stack around `g.c = ${?m}`.
  pure val STACKS: Set[Stack] =
    Set(Alone, AboveNothing, AboveOneReference, AboveTwoReferences, BelowNothing, BelowAReference, ThroughTheObject)

  // fraktor-added: every document of this spec.
  pure val DOCUMENTS: Set[Document] = {
    val texts = Set(Apart, InOneObject, DefinedBelow, ReadBefore, ReadByReference).map(around => Lost(around))
      .union(Set(NoObject, EmptyBelow, EmptyAbove, EntryBelow, EntryAbove, ReadBeside).map(meets => Cycled(meets)))
      .union(Set(Unset, Referenced, UnderReference, ReferencedObject).map(below => Replaced(below)))
      .union(Set(AtTheTarget, AtTheReference, Outside).map(entered => Required(entered)))
      .union(STACKS.map(stack => LooksBack(stack)))
      .union(Set(NoValue, LowerValue, Concatenated).map(behind => LeadsBack(behind)))
    tuples(texts, Set(true, false)).map(((text, env)) => { text: text, env: env })
  }

  // fraktor-added: observed on the config v1.4.9 jar. Whether the entry no longer hides the variable of its name.
  // An object that is resolved has lost its entry for the layers below it, unless one of them has the entry too or a
  // reader has settled it. A cycle settles the entry only when its object merges with another one. An object that has
  // replaced a value hides nothing, wherever that value comes from (`HOCON.md:207-212`). A higher layer that reads the
  // object of the reader does so before the entry is lost, and the object keeps what it has there.
  pure def exposes(text: Text): bool =
    match text {
      | Lost(around) => around == Apart
      | Cycled(meets) => meets.in(Set(NoObject, EmptyBelow))
      | Replaced(below) => below.in(Set(Referenced, UnderReference))
      | Required(_) => false
      | LooksBack(stack) => endsAStack(stack)
      | LeadsBack(_) => false
    }

  // fraktor-added: observed on the config v1.4.9 jar. Whether `${g.c}` comes to the end of a stack of several layers. It
  // finds nothing to look back to there, which is no cycle. A cycle is closed when it reads a stack of one layer.
  pure def endsAStack(stack: Stack): bool =
    stack.in(Set(AboveTwoReferences, BelowNothing, BelowAReference, ThroughTheObject))

  // fraktor-added: `HOCON.md:839-853` of config v1.4.9. A reference that a cycle leaves without a value is missing, and
  // a missing required one is an error. The optional reference of the cycle does not take that back. The field that has
  // the required reference may be resolved first, and then the optional one closes the cycle. A path that leads back to
  // the entry that it stands in is missing, whatever lower layers have. A concatenation has a value only as a whole, so
  // the entry is resolved within it.
  pure def readingOf(document: Document): Reading =
    match document.text {
      | Required(entered) => if (entered == AtTheReference) Written else Fails
      | LooksBack(stack) => if (document.env and exposes(document.text)) Variable else Fails
      | LeadsBack(behind) => if (behind == Concatenated) Written else Missing
      | _ => if (document.env and exposes(document.text)) Variable else Missing
    }

  // fraktor-added: nothing was resolved yet.
  action init: bool = all {
    state' = { document: FIRST, reading: Unread },
    lastAction' = Begin,
  }

  // fraktor-added: a document that ends as the rules say.
  action resolve(document: Document): bool = ends(document, readingOf(document))

  // fraktor-added: a document that ends with `reading`.
  action ends(document: Document, reading: Reading): bool = all {
    state' = { document: document, reading: reading },
    lastAction' = Resolve(document),
  }

  // fraktor-added: next-state relation of the model.
  action step: bool = {
    nondet document = DOCUMENTS.oneOf()
    resolve(document)
  }

  // fraktor-added: negative control, a lost entry still hides its variable from the layers below.
  action mutantHidesALostEntry: bool = ends(FIRST, Missing)

  // fraktor-added: negative control, a cycle settles the entry of an object that merges with nothing.
  action mutantSettlesACycle: bool = ends({ text: Cycled(NoObject), env: true }, Missing)

  // fraktor-added: negative control, a number that a reference has does not count as replaced.
  action mutantForgetsAReplacedValue: bool = ends({ text: Replaced(Referenced), env: true }, Missing)

  // fraktor-added: negative control, the optional reference of a cycle takes back the failure of the required one.
  action mutantForgivesARequiredCycle: bool = ends({ text: Required(AtTheTarget), env: true }, Written)

  // fraktor-added: negative control, the end of a stack of several layers closes a cycle.
  action mutantClosesTheEndOfAStack: bool = ends({ text: LooksBack(BelowAReference), env: true }, Fails)

  // fraktor-added: negative control, a path that leads back to its own entry goes on to the lower layers.
  action mutantReadsBelowItsOwnEntry: bool = ends({ text: LeadsBack(LowerValue), env: true }, Written)

  // fraktor-added: negative control, a lower layer evaluates an object again that a higher one has read.
  action mutantForgetsAReadObject: bool = ends({ text: Lost(ReadByReference), env: true }, Variable)

  // fraktor-added: walks with the negative control of the same name.
  action mutantStepHidesALostEntry: bool = any { step, mutantHidesALostEntry }

  // fraktor-added: walks with the negative control of the same name.
  action mutantStepSettlesACycle: bool = any { step, mutantSettlesACycle }

  // fraktor-added: walks with the negative control of the same name.
  action mutantStepForgetsAReplacedValue: bool = any { step, mutantForgetsAReplacedValue }

  // fraktor-added: walks with the negative control of the same name.
  action mutantStepForgivesARequiredCycle: bool = any { step, mutantForgivesARequiredCycle }

  // fraktor-added: walks with the negative control of the same name.
  action mutantStepClosesTheEndOfAStack: bool = any { step, mutantClosesTheEndOfAStack }

  // fraktor-added: walks with the negative control of the same name.
  action mutantStepReadsBelowItsOwnEntry: bool = any { step, mutantReadsBelowItsOwnEntry }

  // fraktor-added: walks with the negative control of the same name.
  action mutantStepForgetsAReadObject: bool = any { step, mutantForgetsAReadObject }

  // fraktor-added: whether a document was resolved in `state`.
  val isRead: bool = state.reading != Unread

  // fraktor-added: observed on the config v1.4.9 jar, a layer reads the variable of an entry that a higher one has lost.
  val lostEntriesAreExposed: bool = (
    isRead and state.document == { text: Lost(Apart), env: true }
  ) implies state.reading == Variable

  // fraktor-added: observed on the config v1.4.9 jar, an object that merges with nothing leaves the entry unsettled.
  val cyclesAloneSettleNothing: bool = (
    isRead and state.document == { text: Cycled(NoObject), env: true }
  ) implies state.reading == Variable

  // fraktor-added: observed on the config v1.4.9 jar, a value that only a reference has is replaced as any other.
  val referencedValuesAreReplaced: bool = (
    isRead and state.document == { text: Replaced(Referenced), env: true }
  ) implies state.reading == Variable

  // fraktor-added: `HOCON.md:839-853` of config v1.4.9, a required reference fails when it closes the cycle.
  val requiredCyclesFail: bool = (
    isRead and state.document.text.in(Set(Required(AtTheTarget), Required(Outside)))
  ) implies state.reading == Fails

  // fraktor-added: observed on the config v1.4.9 jar, the variable answers at the end of a stack of several layers.
  val endsOfStacksAreExposed: bool = (
    isRead and state.document == { text: LooksBack(BelowAReference), env: true }
  ) implies state.reading == Variable

  // fraktor-added: `HOCON.md:839-853` of config v1.4.9, a stack of one layer that leads back to itself is a cycle.
  val singleLayersCloseCycles: bool = (
    isRead and state.document.text.in(Set(LooksBack(Alone), LooksBack(AboveNothing), LooksBack(AboveOneReference)))
  ) implies state.reading == Fails

  // fraktor-added: observed on the config v1.4.9 jar, a path that leads back to its own entry is missing.
  val ownEntriesAreMissing: bool = (
    isRead and state.document.text.in(Set(LeadsBack(NoValue), LeadsBack(LowerValue)))
  ) implies state.reading == Missing

  // fraktor-added: observed on the config v1.4.9 jar, an object keeps its value in the merge stack that has read it.
  val readObjectsKeepTheirValue: bool = (
    isRead and state.document.text == Lost(ReadByReference)
  ) implies state.reading == Missing

  // fraktor-added: no reader has a variable that the environment lacks.
  val variablesNeedAnEnvironment: bool = not(state.document.env) implies state.reading != Variable

  // fraktor-added: all rules of this spec.
  val invariant: bool = and {
    lostEntriesAreExposed,
    cyclesAloneSettleNothing,
    referencedValuesAreReplaced,
    requiredCyclesFail,
    endsOfStacksAreExposed,
    singleLayersCloseCycles,
    ownEntriesAreMissing,
    readObjectsKeepTheirValue,
    variablesNeedAnEnvironment,
  }

  // fraktor-added: the documents of #3.
  run documentsOfTheIssueTest = init
    .then(resolve(FIRST)).expect(state.reading == Variable and invariant)
    .then(resolve({ text: Cycled(NoObject), env: true })).expect(state.reading == Variable and invariant)
    .then(resolve({ text: Replaced(Referenced), env: true })).expect(state.reading == Variable and invariant)
    .then(resolve({ text: Required(AtTheTarget), env: true })).expect(state.reading == Fails and invariant)
    .then(resolve({ text: LooksBack(BelowAReference), env: true })).expect(state.reading == Variable and invariant)
    .then(resolve({ text: LooksBack(AboveNothing), env: true })).expect(state.reading == Fails and invariant)
    .then(resolve({ text: LeadsBack(LowerValue), env: true })).expect(state.reading == Missing and invariant)
    .then(resolve({ text: Lost(ReadByReference), env: true })).expect(state.reading == Missing and invariant)

  // fraktor-added: the same documents without a variable.
  run nothingIsExposedWithoutAnEnvironmentTest = init
    .then(resolve({ ...FIRST, env: false })).expect(state.reading == Missing and invariant)
    .then(resolve({ text: Replaced(Referenced), env: false })).expect(state.reading == Missing and invariant)
    .then(resolve({ text: LooksBack(BelowAReference), env: false })).expect(state.reading == Fails and invariant)

  // fraktor-added: each negative control breaks the invariant.
  run mutantsBreakTheInvariantTest = init
    .then(mutantHidesALostEntry).expect(not(invariant))
    .then(mutantSettlesACycle).expect(not(invariant))
    .then(mutantForgetsAReplacedValue).expect(not(invariant))
    .then(mutantForgivesARequiredCycle).expect(not(invariant))
    .then(mutantClosesTheEndOfAStack).expect(not(invariant))
    .then(mutantReadsBelowItsOwnEntry).expect(not(invariant))
    .then(mutantForgetsAReadObject).expect(not(invariant))
}
