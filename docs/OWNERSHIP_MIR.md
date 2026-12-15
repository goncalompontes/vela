# Vela Ownership, Destructive Moves, & Polonius Borrow Checking (MIR)

Vela's Mid-level IR (**MIR**) is a control-flow graph (CFG) of basic blocks generated **after monomorphization**. Running ownership and borrow checking on monomorphized MIR simplifies row-splitting, disjoint field borrows, and self-referential `!Move` tracking.

---

## 1. Ownership & Evaluation Semantics

- **Strict Left-to-Right Evaluation**: Function arguments, tuple/record fields, and binary operators evaluate strictly left-to-right.
- **Affine by Default**: Every non-`Copy` value has a single owner. If not moved before scope exit, the compiler inserts a `Drop(place)` call.
- **Opt-in `@linear` Types**: Nominal types marked `@linear` cannot be implicitly dropped; they must be destructively moved along every CFG path.
  - Structural records `{ l1: T1, ... }` are `@linear` if any of their field types is `@linear`.
- **Destructive Moves**: Moving a value transfers ownership and marks the source place as `Moved` (uninitialized). No moved-from zombie state exists.
- **`Copy` vs `Clone`**: `Copy` is implicit bitwise duplication; `Clone` is explicit via `.clone()`.
- **Canonical Drop Order**: Fields of a record are dropped in **canonical label order** (or dependency order when self-borrows exist—see §5), and local variables in reverse declaration order.

---

## 2. Row-Splitting in MIR

```text
take_name :: fn<R>(user: { name: String, ..R }) -> (String, { ..R }) {
    { name, ..rest } := user
    return (name, rest)
}
```

Once monomorphized (e.g., `R = { age: i32, active: bool }`):
1. `user` has concrete layout `{ age: i32, active: bool, name: String }`.
2. `{ name, ..rest } := user` lowers to:
   - `name = Move(user.name)`
   - `rest = Record { age: Move(user.age), active: Move(user.active) }`
3. Every field of `user` is `Moved`, so `user` is completely `Moved` (no `Drop` is emitted for `user`).

---

## 3. MIR Representation & Initialization Lattice

A **Place** is a local variable plus projections (`Local(id)`, `Field(place, label)`, `Deref(place)`).
At each CFG point, every place has an initialization state (`Initialized`, `Moved`, or `MaybeMoved`):
- `Move(place)` requires `Initialized` (and no active loans overlapping `place`) and sets `place` to `Moved`.
- `Drop(place)` emits a destructor if `Initialized`, is a no-op if `Moved`, and uses a dynamic drop-flag if `MaybeMoved` (disallowed for `@linear` types).

---

## 4. Polonius-Style Alias-Based Borrow Checking

Vela uses an **alias-based (Polonius) formulation** rather than lexical or pure-NLL lifetimes:

- **Loans (`L`)**: Every `ref place` or `mut place` expression creates a distinct loan `L`.
- **Origins (`O`)**: Every reference type `ref(O) T` / `mut(O) T` carries an **origin** representing the set of loans it may alias.
- **Subset Constraints**: Assignments and calls emit `O1 ⊆ O2` at MIR edges, propagating loans through the CFG.
- **Liveness & Invalidation**: A loan `L` is **live** at program point `P` if any origin containing `L` is live at `P`. Accessing/mutating/moving a place overlapping `L`'s borrowed place at `P` while `L` is live is a borrow error.
- **Implicit Reborrowing**: Passing `r: mut T` to a function automatically reborrows (`mut *r`) instead of consuming `r`.
- **Disjoint Field Borrows**: Because duplicate row labels are disallowed, `mut r.x` and `mut r.y` have disjoint projection paths and never conflict.

---

## 5. Self-Referential & Immovable Values (`Move`)

Unlike languages that assume every value is freely relocatable by `memcpy`, Vela tracks **relocatability (`Move`)** directly via reachability:

- **Internal `self`-Reachability**: If a record/struct holds a borrow whose origin reaches a sibling field of the same value (`self`), that value is marked **`!Move` (immovable)** while the internal loan is active.
- **In-Place Construction**: Values with internal borrows are constructed directly in their destination slot (guaranteed placement / RVO), so internal pointers remain valid without `Pin` or `unsafe`.
- **Operations on `!Move` Values**:
  - Cannot be relocated via `Move(whole)`.
  - Can be borrowed (`ref`, `mut`) normally.
  - Can be **deconstructed/row-split** if the borrower field is consumed/dropped first (ending the internal loan and making the remaining fields `Move` again).
  - **Drop Order**: Borrower fields are dropped *before* the fields they reach.
- **Generic `Move` Bound**: Generic type parameters `T` default to `T: Move`; functions that only borrow `T` can opt into `T: ?Move`.

---

## 6. Future Extensions (`v0.2+`)

The following are intentionally deferred from Core v0.1, with clean extension points in this model:
- **Mezzo-style Adoption & Abandon**: Dynamic ownership escape hatches for cyclic graphs and shared caches.
- **Full Effect / Capability Capture Sets**: Generalizing origins `O` to track algebraic effects and scoped capabilities.

---

## 7. Implemented v0.1 MIR (`vela-mir`)

The first implemented slice lowers the typed `CheckedProgram` after monomorphization and runs ownership checks on the resulting CFG.

### Monomorphization & Typed Lowering
- Generic free functions and `impl` methods are instantiated per call. A `MonoKey` records the callee plus concrete type/row substitutions; identical keys are deduplicated with a deterministic ordered map.
- Roots are all non-generic functions, or only `main` when it exists. Generic roots are reached through concrete call sites.
- Typed facts persisted on `CheckedProgram` for lowering: resolved function signatures, instantiated call targets (function/method/variant/builtin), static value targets, pattern binding types and variant indices, data layouts, field/variant types, module globals, and per-expression types.
- Method receivers, implicit call-mode borrows, and variant constructors lower to explicit MIR borrow/aggregate operations.

### CFG MIR
- `MirBody` contains locals (return place at `_0`, parameters next, then temporaries), basic blocks, statements, terminators, loans, origins, and subset constraints.
- Places are a local plus projections: `Deref`, `Field`, `TupleField`, `Index`, `Downcast`, and `VariantField`. Each typed projection retains its resolved type so codegen and later passes do not re-derive it.
- Statements cover assignment, explicit `Drop`, `StorageLive`/`StorageDead`, and no-op; rvalues include use/copy/move, borrow, binary/unary operations, aggregates (tuple/array/record/nominal/variant), calls, `len`, and `discriminant`.
- Terminators cover `Goto`, boolean `Switch`, `SwitchVariant`, `Return`, and `Unreachable`.
- `if`, `while`, `loop`, `for`, `match`, records, tuples, arrays, variant construction, and pattern destructuring lower to structured CFG blocks.

### Initialization, Moves, Drops, and `@linear`
- A forward dataflow computes per-place `Uninit | Init | Moved | MaybeMoved` states at every reachable CFG point. Reads/moves require definite initialization; moves mark the place and its descendants; writes reinitialize them.
- `Drop` insertion runs at scope/function exits in reverse declaration order. Non-`Copy`, non-`@linear` locals/parameters with drop glue emit `Drop`; moved values simply make the drop a no-op.
- `@linear` is parsed as a data-declaration attribute. Linear values are non-`Copy`, cannot be implicitly dropped or overwritten while initialized, and must be moved/consumed on every returning path.
- Moves out of a borrowed place (`Deref`) are rejected, and `out` parameter pointees must be initialized on every return path.

### Loans, Origins & Polonius-Style Borrow Checking
- Each `ref place` / `mut place` creates a `Loan` with an owned `Origin`. Call results that return references create a fresh origin; argument origins are connected with `Origin ⊆ Result` subset constraints.
- Origin-flow dataflow tracks which origin sets each local reference may hold at CFG points. Backward liveness computes live origins at each statement; subset constraints propagate liveness from super- to sub-origins.
- Loans whose origins are live are checked against reads, writes, moves, drops, and new borrows. Shared loans permit shared reads, but any write/move/drop or mutable borrow conflicts; exclusive loans conflict with every other access. Unique row labels make disjoint field projections (`p.x` vs `p.y`) provably non-overlapping.
- Moving a whole value while a live loan overlaps one of its subplaces is reported as an `!Move` violation ("immovable while ... is borrowed"). Returning a reference borrowed from a local is rejected as not living long enough.
- Loans and origins are retained on the body for later optimization/alias metadata; MIR currently performs no optimization passes.

### Inspection
- `MirProgram::text()`, `json()`, and `dot()` render locals, blocks, statements, loans, origins, and constraints.
- `velac mir <file> [--json|--dot]` dumps MIR; `Analysis` in `vela-inspect` exposes `mir_text()`, `mir_json()`, `mir_dot()`, and the playground JSON includes a `mir` field. MIR diagnostics flow through `velac check`, the LSP, and the playground.

### Current Limitations
- No effect inference/annotation checking yet; effect metadata is a later pass.
- No `VariantState` fact table beyond the refined enum types already produced by `vela-types`.
- Trait method dispatch is monomorphized for the concrete receiver; no devirtualization/coherence solver.
- No lambda/function-pointer MIR representation yet; indirect calls are represented but closures are rejected.
- Layout/size computation and optimization passes are deferred to `vela-codegen` and `vela-opt`.
