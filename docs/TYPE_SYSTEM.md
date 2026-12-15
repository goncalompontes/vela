# Vela Type System, Row Unification, & Tier 2 Staging

## 1. Kinds and Core Types

Vela's type system is stratified into three kinds:

- **`Type`**: Concrete and polymorphic value/reference types:
  - Primitives: `i32`, `i64`, `f64`, `bool`, `String`, `()`
  - Functions: `fn(T1, T2) -> R`
  - References: `ref(O) T` (shared, `Copy`) and `mut(O) T` (exclusive, affine/move-only), where `O` is a **reachability/origin set** (inferred locally; written as source parameter names at function boundaries when returning borrows).
  - Structural Records: `{ R }` (shorthand for `Record<R>`)
  - Structural Variants: `[ R ]` (shorthand for `Variant<R>`)
  - Staged Code: `Expr<T>` (a type-checked AST fragment of type `T` at stage `n + 1`)
- **`Row`**: An unordered map from unique `Label`s to `Type`s, optionally terminated by a row variable `..R`:
  - Closed row: `x: i32, y: f64`
  - Open row: `x: i32, ..R`
  - Empty row: `` (empty)
- **`Origin` (Reachability Set)**: A set of variable/loan origins that a borrow or closure may alias.

### Variance & Subtyping on Origins
- If `O1 ⊆ O2`, then `ref(O1) T` is a subtype of `ref(O2) T` (smaller reachability set = fewer aliasing constraints).
- `ref(O) T` is **covariant** in `T`; `mut(O) T` is **invariant** in `T` (covariant in `O`).
- Functions `fn(A) -> B` are contravariant in `A` and covariant in `B`.

---

## 2. Unique-Label Row Unification

Because Vela **disallows duplicate labels**, every row variable `R` carries a **lacks constraint** `Lacks(R, {l1, l2, ...})` (written `R \ {l1, l2, ...}`), meaning `R` cannot be instantiated with any row containing `l1`, `l2`, etc.

### Unification Rules

Given two rows to unify:

1. **Same head label** (`{ l: T1, ..R1 } ~ { l: T2, ..R2 }`):
   - Unify `T1 ~ T2`
   - Unify `R1 ~ R2`
2. **Different head labels** (`{ l1: T1, ..R1 } ~ { l2: T2, ..R2 }` where `l1 != l2`):
   - Check that `l1` is not in the lacks-set of `R2` and `l2` is not in the lacks-set of `R1` (otherwise emit a duplicate/forbidden label type error).
   - Introduce a fresh row variable `R3` with `Lacks(R3, Lacks(R1) ∪ Lacks(R2) ∪ {l1, l2})`.
   - Unify `R1 ~ { l2: T2, ..R3 }`
   - Unify `R2 ~ { l1: T1, ..R3 }`
3. **Closed vs. Open**:
   - `{ l: T, ..R } ~ {}` fails (missing label `l`).
   - `{ ..R } ~ { l1: T1, ... }` succeeds if `l1` is not in `Lacks(R)`, binding `R` to `{ l1: T1, ... }`.

### Why Unique Labels Help
- **Unambiguous Projection**: `r.x` always refers to the single `x` field.
- **Disjoint `&mut` Borrowing**: `(&mut r.x, &mut r.y)` is always sound because `x != y` is enforced by the row type.
- **Clean Row-Splitting**: `let { x, ..rest } = r` guarantees `rest` does not contain `x`.

---

## 3. Traits & Monomorphization

Traits provide ad-hoc polymorphism and integrate with row constraints:

```text
Clone :: trait {
    clone: fn(ref Self) -> Self
}

// Structural trait derivation for any record whose fields are Clone
impl<R> Clone for { ..R } where R: AllFields<Clone> { ... }
```

### Canonical Field Layout & Variant Exhaustiveness
- **Canonical Record Layout**: `{ x: i32, y: bool }` and `{ y: bool, x: i32 }` are identical types with identical memory layout. Fields are laid out deterministically in **lexicographical label order** (with standard alignment padding).
- **Variant Exhaustiveness**:
  - A closed variant `[ A(i32) | B(String) ]` requires arms covering every tag.
  - An open variant `[ A(i32) | ..R ]` requires arms for each statically named tag (`A`) plus a row-rest arm (`..other => ...`) that binds `other: [ ..R ]` with `A` removed.

### Trait Coherence & Orphan Rules
- **Orphan Rule**: An `impl Trait for Type` is valid only if either `Trait` or `Type` is defined in the current package.
- **Structural Blanket Impls**: Blanket impls over open rows (e.g., `impl<R> Clone for { ..R }`) must be defined in the same package as `Trait`, preventing conflicting structural implementations across packages.
- **No Overlapping Impls**: Two `impl`s for the same `Trait` must not unify on any concrete type (specialization is deferred to `v0.2+`).

### AOT Monomorphization
- Every polymorphic function `fn f<T, R>(...)` is monomorphized for each concrete instantiation `(T, R)` reachable from `main` (or exported symbols).
- After monomorphization, every `{ ..R }` becomes a concrete struct layout with **statically known byte offsets**, so `r.x` compiles to a direct memory offset load/store with zero runtime overhead.

---

## 4. Tier 2: Typed Multi-Stage Programming

Tier 2 staging runs **with full type, trait, and row information**, bridging `comptime` execution and typed code generation:

- **`Expr<T>`**: Represents a type-checked code fragment that evaluates to `T` at runtime.
- **`quote { ... }`**: Lifts an expression of type `T` into `Expr<T>`.
- **`splice(e)`**: Unquotes an `e: Expr<T>` inside a `quote { ... }` block, inserting the generated AST node.

### Cross-Stage Persistence (`Lift`) & Ownership
- Because Vela enforces destructive moves and ownership, a `comptime` heap allocation cannot be shared directly with the runtime binary.
- Variables defined at `comptime` and referenced inside `quote { ... }` must implement the **`Lift`** trait (primitives, strings, and structural records/variants whose fields are `Lift`), which embeds them as constant/serialized data in the generated runtime code.
- Non-`Lift` `comptime` values (such as compiler `TypeInfo` or `@linear` compile-time handles) remain strictly at `comptime`.

### Hygienic `quote` Binders & Row Reflection
- **`quote` Hygiene**: Local bindings introduced inside `quote { let x = ...; splice(e) }` are hygienic by default (using Sets of Scopes), so `x` cannot accidentally capture or be captured by variables in `e`.
- **Row & Trait Reflection**: Generic `comptime` functions over `<T, R>` receive compile-time `Type<T>` / `RowInfo<R>` descriptors, allowing type-safe iteration over `fields_of<R>()` to synthesize `Expr<...>` code (e.g., zero-overhead `Debug`, `Clone`, or serialization).

---

## 5. Implemented v0.1 Checker (`vela-types`)

The current checker implements the following surface semantics over a resolved `Program`/`Module` tree. Tier 2 `comptime` evaluation, full trait solving/coherence, and optimization passes are deferred.

### Bidirectional Checking & Local Inference
- Expressions synthesize a `TypeId` in a `TypeStore` arena; an expected type drives coercion via unification.
- Inference is local and flow-sensitive: no Hindley-Milner let-generalization. Function parameters require explicit type annotations; a missing return type means `()`.
- Integer and float literals start as kinded metavariables that default to `i32` / `f64`; there are no implicit numeric conversions between widths.
- `return`, `break`, `continue`, `panic`, and non-terminating loops diverge as `Never` (`!`), which coerces to any expected type but never the reverse.
- Divergence propagates through blocks, branches, matches, loops, and operator/call operands; `loop` expressions infer their joined `break` value types, and inaccessible diverging arms are excluded from flow joins.
- Numeric/scalar `as` casts and explicit `!` annotations are supported.
- Unconstrained type variables left after inference produce diagnostics instead of leaking into codegen.
- `Error` types suppress cascading diagnostics.

### Paths, Modules & Programs
- Every named type/value resolution goes through paths, not bare strings, backed by a `Program` with `ModuleId`/`DefId` identities.
- Supported declarations: inline modules `name :: mod { ... }`, file modules `name :: mod "file.vl"`, `use path.{ A, B }` / `use path::Item` with aliases, and `pub` visibility.
- Relative paths resolve within the current module; `crate::`, `self::`, and `super::` are recognized prefixes.
- Visibility is module-based: private definitions are visible to their defining module and descendants; `pub` exports them.

### Tagged Unions, Subtyping & Flow Refinement
- Nominal enums (`Enum :: data [ A(..) | B | .. ]`) have a named type with a tag set (`TypeKind::Enum { def, args, tags }`). Variant paths (`Enum::Variant`) are subtypes of the full enum, and trait impls apply to the enum type (variants inherit them).
- Pattern matching refines the scrutinee in place: matching `Enum::A` narrows a local or reference place to the singleton tag set `{A}`. Assigning a different variant to a `mut` place widens the tag set to the union (`Enum`), and passing a mutable argument widens the caller's place accordingly.
- `mut`/`out` parameters are checked at function exit so their final refinement cannot widen past the declared refined type (e.g. `mut Enum::A` may not be reassigned to `B`).
- Exhaustiveness checks are performed for nominal enums and closed structural variants; open structural variants use width/row unification with unique-label `Lacks` constraints.

### References, Views & Strings
- Reference forms are `ref T` (shared, `Copy`, frozen), `mut T` (exclusive, affine, auto-reborrow/downgrade), `own T` (owning unique pointer), and `out T` (write-only parameter view). By-value `T` is the moved case; there is no separate `take` reference in v0.1.
- Auto-deref applies to field access, indexing, method receivers, and match scrutinees through `ref`/`mut`/`own`.
- Strings distinguish owned `String` from borrowed `str` views; string literals have type `ref str`.
- Origin/reachability sets and move/loan checking are planned for the MIR layer; `vela-types` tracks the reference modes and flow states needed for bidirectional checks.

### Trait & Impl Checking
- `trait` declarations store resolved member signatures; `impl [Trait for] Type` methods are registered and resolved through method calls with auto-deref and mutable receiver widening.
- Trait impls are checked for missing members, extra members, signature conformance, duplicate method definitions, and conflicting impls; `where T: Trait` bounds are enforced at call sites and generic trait calls dispatch to monomorphized impl methods.
- Structural variants support construction, exhaustive pattern matching, and width coercion (including C layout conversion helpers).
- Remaining future work: associated types, default methods, dynamic dispatch, UFCS, orphan rules, blanket impls, and capturing closures.

### Optimization Readiness
- The checker preserves resolved definition IDs, source spans, per-expression types, refinement/tag sets, reference modes, and row constraints so future optimization and MIR passes can consume semantic facts without re-deriving them. No optimization passes run in v0.1.
- Design research for future optimization-enabling semantics (aliasing/`noalias`, purity, ownership/escape facts) lives in `docs/OPTIMIZATION_SEMANTICS.md` on the `research/optimization-semantics` branch.
