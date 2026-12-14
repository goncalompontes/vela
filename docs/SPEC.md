# Vela Language Specification (Draft)

> **Status**: Working design document.

## 1. Design Goals

1. **AOT Compiled & Bootstrapped in Rust**: Compiles directly to native machine code without a garbage collector.
2. **Imperative with Functional Taste**: Statements, loops, and in-place mutation coexist with expressions, algebraic variants, pattern matching, and row polymorphism.
3. **Value Semantics + Explicit Ownership**: Values are independent by default, moves are destructive, and pointer/borrow semantics (`&T`, `&mut T`, uniqueness) are explicit.
4. **Monomorphized Row Polymorphism & Traits**: Extensible records and variants with zero runtime overhead.
5. **Non-Lisp Homoiconic Macros + Multi-Stage Programming**: Braced syntax backed by a uniform group tree (Tier 1) plus typed compile-time staging (Tier 2).

---

## 2. Memory, Ownership, and Moves

- **Destructive Moves**: Assigning or passing a non-`Copy` value transfers ownership and invalidates the source binding at compile time (no moved-from zombie state).
- **`Copy` and `Clone` Traits**:
  - `Copy`: Implicit bitwise duplication for plain value types.
  - `Clone`: Explicit duplication via `.clone()`.
- **Affine by Default, Opt-in Linear**:
  - Unused affine values are automatically cleaned up via `Drop`.
  - Types marked `@linear` must be explicitly consumed along every control-flow path.
- **Reachability-Tracked Borrows (`ref T`, `mut T`)**:
  - Shared immutable borrows (`ref T`) and exclusive mutable borrows (`mut T`) without `'a` lifetime-parameter soup.
  - Borrows track **reachability sets** (which bindings/origins they may alias). Locally inferred; at function boundaries, returned borrows name their source parameter(s) (e.g., `fn first(xs: ref [T]) -> ref(xs) T`).
  - Disjoint field borrows (e.g., `mut r.x` and `mut r.y`) are permitted simultaneously.
- **Self-Referential & Immovable Values (`Move`)**:
  - A value containing an internal borrow of itself (`self`-reachability) is automatically **non-relocatable (`!Move`)** while that internal borrow is active—no `Pin` wrapper required.
  - Self-referential values are constructed in-place, can be borrowed via `ref` / `mut`, and are dropped in dependency order (borrower before borrowed).

---

## 3. Row Polymorphism & Traits

### 3.1 Unique-Label Rows
Duplicate labels within a single record or variant row are **disallowed**. This guarantees unambiguous field resolution and sound disjoint mutable borrowing on row-polymorphic records.

### 3.2 Extensible Records
```text
move_right :: fn<R>(p: mut { x: f64, ..R }, dx: f64) {
    p.x += dx
}

take_name :: fn<R>(user: { name: String, ..R }) -> (String, { ..R }) {
    { name, ..rest } := user
    return (name, rest)
}
```
*Note*: `{ name, ..rest } := user` performs a destructive move of `name` and binds `rest` to the remaining fields.

### 3.3 Extensible Variants
```text
handle_err :: fn<R>(res: [ Ok(i32) | Err(String) | ..R ]) -> [ Ok(i32) | ..R ] {
    match res {
        Ok(v) => Ok(v),
        Err(msg) => panic(msg),
        ..other => other,
    }
}
```

### 3.4 Nominal Types & Unified Bindings
Every static/comptime declaration follows `<name> :: <kind> <constructor>` (`fn`, `data`, `alias`, `trait`, `macro`, `comptime`), runtime bindings use `:=` / `: T =`, and `=` is always imperative reassignment:
```text
Point :: data { x: f64, y: f64 }                     // Nominal struct
Meters :: data (f64)                                 // Nominal tuple struct
Color :: data [ Red | Green | Blue ]                 // Enum
Option<T> :: data [ Some(T) | None ]                 // Discriminated union
HasId :: alias { id: u64 }                           // Structural type alias
```

### 3.5 Traits & Monomorphization
Traits and row constraints are resolved as qualified types and **monomorphized** during AOT compilation so that field projections (`r.x`) and trait calls compile to static offsets and direct calls.

---

## 4. Syntax & Two-Tier Staged Macros

### 4.1 Braced Shrubbery Surface Syntax
Vela uses braces `{ ... }`, brackets `[ ... ]`, and parentheses `( ... )` to delimit blocks and groups. Before building the typed AST, the parser produces a **uniform Shrubbery-like group tree** (inspired by Rhombus/Honu) with multiple binding spaces (expressions, patterns, types).

### 4.2 Tier 1: Hygienic Syntactic Macros
- Operate on the Shrubbery group tree *before* type checking.
- Hygienic via lexical scope sets, preventing accidental variable capture.
- Ideal for custom control flow, embedded DSLs, and syntactic sugar.

### 4.3 Tier 2: Typed Multi-Stage Programming
- Operates *after* or *during* type/trait/row resolution.
- Uses `comptime` functions, typed quotations (`quote { ... }` / `Expr<T>`), and splices (`splice(...)`), inspired by MetaML, MacoCaml, and Scala 3.
- Can inspect row fields and trait implementations at compile time to generate specialized, type-safe code.

---

## 5. Modules & Namespaces

- **Core `v0.1` Modules**: File-based or inline `math :: mod { ... }` namespaces with `pub` visibility (private by default) and `use math.{ Vec2, add }` imports.
- **`v0.2+` Extension**: `comptime`-returned `mod { ... }` namespaces and scoped/explicit trait impls (inspired by *Modular Type Classes* and *1ML*) for multiple implementations per type without newtype wrappers.
