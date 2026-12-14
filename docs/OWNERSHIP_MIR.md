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
